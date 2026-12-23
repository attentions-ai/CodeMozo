# judge.rb <work> <out>: what each name in the Ruby code means, by Ruby's own parser (Prism) and
# Sorbet's language server with every file checked as `typed: true`. Static only: no code is run.
#
# defs.tsv  file, name, kind, line, start, end   (name as CodeMozo writes it: `A.B.method`)
# refs.tsv  file, line, column, name, kind, outer function, meaning ("" = the judge does not know,
#           "outside" = code that is not in the corpus, else file::name)
# bases.tsv child, parent (file::name)
require "prism"
require "json"
require "open3"
require "fileutils"

WORK, OUT = ARGV
SORBET = File.join(Gem::Specification.find_by_name("sorbet-static").gem_dir, "libexec", "sorbet")
FILES = Dir.glob("**/*.rb", base: WORK).sort

def code_units(loc_line, byte_col, lines)
  text = lines[loc_line - 1] || ""
  prefix = text.byteslice(0, byte_col) || ""
  prefix.force_encoding("UTF-8")
  prefix.valid_encoding? ? prefix.encode("UTF-16LE").bytesize / 2 : byte_col
end

# ---------- definitions ----------
Def = Struct.new(:file, :name, :kind, :line, :start, :end_line, :short, :in_block)
DEFS = []
BY_LINE = Hash.new { |h, k| h[k] = [] } # [file, line] -> defs
CLASS_FILES = Hash.new { |h, k| h[k] = [] } # qual -> files
PARSED = {}

class Defs < Prism::Visitor
  def initialize(file)
    @file, @nesting, @blocks = file, [], 0
  end

  # A method written in a block, as in `describe ... do def helper`, belongs to that block's code.
  def visit_block_node(node)
    @blocks += 1
    super
    @blocks -= 1
  end

  def add(name, kind, line, node, short)
    d = Def.new(@file, name, kind, line, node.location.start_line, node.location.end_line, short, @blocks > 0)
    DEFS << d
    BY_LINE[[@file, line]] << d
  end

  def qual(short) = (@nesting + [short]).join(".")

  def scope(node, path)
    parts = path.delete_prefix("::").split("::")
    saved, blocks = @nesting, @blocks
    @blocks = 0
    @nesting = path.start_with?("::") ? parts : @nesting + parts
    q = @nesting.join(".")
    add(q, "class", node.constant_path.location.start_line, node, parts.last)
    CLASS_FILES[q] << @file unless CLASS_FILES[q].include?(@file)
    yield
    @nesting, @blocks = saved, blocks
  end

  def visit_class_node(node) = scope(node, node.constant_path.slice) { super }
  def visit_module_node(node) = scope(node, node.constant_path.slice) { super }

  def visit_def_node(node)
    add(qual(node.name.to_s), "function", node.name_loc.start_line, node, node.name.to_s)
    super
  end

  def visit_call_node(node)
    if node.receiver.nil? && %i[attr_reader attr_writer attr_accessor attr].include?(node.name) && node.arguments
      node.arguments.arguments.grep(Prism::SymbolNode).each do |s|
        name = s.unescaped
        add(qual(name), "function", s.location.start_line, node, name) unless node.name == :attr_writer
        add(qual("#{name}="), "function", s.location.start_line, node, "#{name}=") if %i[attr_writer attr_accessor].include?(node.name)
      end
    end
    if node.receiver.nil? && node.name == :alias_method && node.arguments&.arguments&.first.is_a?(Prism::SymbolNode)
      s = node.arguments.arguments.first
      add(qual(s.unescaped), "function", s.location.start_line, node, s.unescaped)
    end
    super
  end

  def visit_alias_method_node(node)
    name = node.new_name.respond_to?(:unescaped) ? node.new_name.unescaped : node.new_name.slice
    add(qual(name), "function", node.location.start_line, node, name)
    super
  end

  def visit_constant_write_node(node)
    add(qual(node.name.to_s), "constant", node.name_loc.start_line, node, node.name.to_s)
    super
  end
end

FILES.each do |f|
  result = Prism.parse_file(File.join(WORK, f))
  PARSED[f] = result
  Defs.new(f).visit(result.value)
end

BY_QUAL = Hash.new { |h, k| h[k] = [] }
DEFS.each { |d| BY_QUAL[d.name] << d }
BY_START = Hash.new { |h, k| h[k] = [] }
DEFS.each { |d| BY_START[[d.file, d.start]] << d if d.kind == "function" }

# A class written in several files is where the first file by path has it, as CodeMozo says.
# A repository sees its own files and the gems of others: files in a `lib` folder, not in one of
# tests or examples. A class that many files open is at the first of them that the repository sees.
def gem?(f)
  dirs = f.split("/")[0..-2]
  dirs.include?("lib") && (dirs & %w[spec test tests example examples]).empty?
end

def repo_of(f) = f.split("/").first

def home(qual, repo) = CLASS_FILES[qual].select { |f| repo_of(f) == repo || gem?(f) }.min

HOMES = Set.new
CLASS_FILES.each_key do |q|
  CLASS_FILES[q].map { |f| repo_of(f) }.uniq.each { |r| HOMES << [q, home(q, r)] }
  gems = CLASS_FILES[q].select { |f| gem?(f) }
  HOMES << [q, gems.min] unless gems.empty?
end

File.open(File.join(OUT, "defs.tsv"), "w") do |out|
  DEFS.each do |d|
    next if d.kind == "class" && !HOMES.include?([d.name, d.file])
    out.puts [d.file, d.name, d.kind, d.line, d.start, d.end_line].join("\t")
  end
end

FUNCS = Hash.new { |h, k| h[k] = [] }
DEFS.each { |d| FUNCS[d.file] << [d.start, d.end_line, d.name] if d.kind == "function" }

def outer(file, line)
  best = nil
  FUNCS[file].each do |s, e, n|
    best = [s, e, n] if s <= line && line <= e && (best.nil? || ([s, -e] <=> [best[0], -best[1]]) < 0)
  end
  best ? best[2] : ""
end

# ---------- uses ----------
Use = Struct.new(:file, :line, :col, :name, :kind, :pos, :base_of)
USES = []
OPERATOR = /\A[^a-zA-Z_]/

class Uses < Prism::Visitor
  def initialize(file, lines)
    @file, @lines, @classes = file, lines, []
  end

  def use(name, kind, loc, base_of = nil)
    pos = { line: loc.start_line - 1, character: code_units(loc.start_line, loc.start_column, @lines) }
    USES << Use.new(@file, loc.start_line, loc.start_column + 1, name, kind, pos, base_of)
  end

  def constant(node, kind = "ref", base_of = nil)
    case node
    when Prism::ConstantReadNode then use(node.name.to_s, kind, node.location, base_of)
    when Prism::ConstantPathNode
      loc = node.respond_to?(:name_loc) ? node.name_loc : node.child.location
      use(node.name.to_s, kind, loc, base_of)
    end
  end

  def visit_class_node(node)
    @classes.push(node)
    constant(node.superclass, "ref", node) if node.superclass
    visit(node.body) if node.body
    @classes.pop
  end

  def visit_module_node(node)
    @classes.push(node)
    visit(node.body) if node.body
    @classes.pop
  end

  def visit_constant_read_node(node) = constant(node)
  def visit_constant_path_node(node) = constant(node)

  def visit_call_node(node)
    name = node.name.to_s
    if %w[include extend prepend].include?(name) && node.receiver.nil? && node.arguments && @classes.any?
      node.arguments.arguments.each { |a| constant(a, "ref", @classes.last) }
      return
    end
    if %w[require require_relative].include?(name) && node.receiver.nil?
      return super
    end
    if node.message_loc && name !~ OPERATOR && !%w[[] []=].include?(name)
      creates = name == "new" && node.receiver.is_a?(Prism::ConstantReadNode) || name == "new" && node.receiver.is_a?(Prism::ConstantPathNode)
      use(name, creates ? "new" : "call", node.message_loc)
    end
    super
  end
end

FILES.each do |f|
  lines = File.binread(File.join(WORK, f)).split("\n", -1)
  Uses.new(f, lines).visit(PARSED[f].value)
end
$stderr.puts "#{FILES.size} files, #{DEFS.size} definitions, #{USES.size} uses"

# ---------- Sorbet ----------
# Several servers, each with whole files, answer in parallel. Their answers are kept, so the
# meanings can be worked out again without asking.
ANSWERS = File.join(OUT, "answers.json")

def send_msg(io, msg)
  body = JSON.generate(msg.merge(jsonrpc: "2.0"))
  io.write("Content-Length: #{body.bytesize}\r\n\r\n#{body}")
  io.flush
end

def read_msg(io)
  length = nil
  while (line = io.gets)
    line = line.strip
    break if line.empty?
    length = line.split(":", 2)[1].to_i if line.downcase.start_with?("content-length")
  end
  return nil unless length
  JSON.parse(io.read(length))
end

def ask(root, indexes, answers, done)
  stdin, stdout, err, _wait = Open3.popen3(SORBET, "--lsp", "--disable-watchman", "--typed=true", "--max-threads=2",
                                           "--quiet", "--no-error-count", "--dir", root)
  Thread.new { err.each_line { |_| } }
  send_msg(stdin, id: "init", method: "initialize", params: { processId: nil, rootUri: "file://#{root}", capabilities: {} })
  loop do
    m = read_msg(stdout) or abort("sorbet ended")
    break if m["id"] == "init"
  end
  send_msg(stdin, method: "initialized", params: {})
  want = indexes.size
  got = 0
  reader = Thread.new do
    while got < want && (m = read_msg(stdout))
      next unless m["id"].is_a?(String) && m["id"].start_with?("u")
      answers[m["id"][1..].to_i] = m["result"] || []
      got += 1
      done[0] += 1
    end
  end
  indexes.each do |i|
    u = USES[i]
    uri = "file://#{File.join(root, u.file)}"
    send_msg(stdin, id: "u#{i}", method: "textDocument/definition", params: { textDocument: { uri: uri }, position: u.pos })
  end
  reader.join
  stdin.close rescue nil
end

if File.exist?(ANSWERS)
  answers = JSON.parse(File.read(ANSWERS))
else
  # A repository is checked with all of its own code and only the `lib` code of the others, as
  # it runs with them as gems: their tests are never loaded with it.
  answers = Array.new(USES.size)
  done = [0]
  libs = FILES.select { |f| gem?(f) }
  FILES.map { |f| f.split("/").first }.uniq.each do |repo|
    root = "/tmp/ws/#{repo}"
    FileUtils.rm_rf(root)
    (FILES.select { |f| f.start_with?("#{repo}/") } | libs).each do |f|
      FileUtils.mkdir_p(File.dirname(File.join(root, f)))
      FileUtils.cp(File.join(WORK, f), File.join(root, f))
    end
    by_file = USES.each_index.select { |i| USES[i].file.start_with?("#{repo}/") }.group_by { |i| USES[i].file }.values
    slices = Array.new(6) { [] }
    by_file.sort_by { |is| -is.size }.each { |is| slices.min_by(&:size).concat(is) }
    workers = slices.reject(&:empty?).map { |is| Thread.new { ask(root, is, answers, done) } }
    workers.each(&:join)
    $stderr.puts "#{repo}: #{done[0]} of #{USES.size} asked"
    FileUtils.rm_rf(root)
  end
  File.write(ANSWERS, JSON.generate(answers))
end

# ---------- meanings ----------
def meaning(u, result)
  result = [result] if result.is_a?(Hash)
  return "" if result.nil? || result.empty?
  places = result.map do |loc|
    loc = { "uri" => loc["targetUri"], "range" => loc["targetSelectionRange"] || loc["targetRange"] } if loc.key?("targetUri")
    uri = loc["uri"].to_s
    next "outside" unless uri.start_with?("file:///tmp/ws/")
    file = uri.delete_prefix("file:///tmp/ws/").split("/", 2)[1]
    line = loc["range"]["start"]["line"] + 1
    # Sorbet puts the methods of `attr_reader :a,\n :b` on the line where the call starts.
    here = BY_LINE[[file, line]] | BY_START[[file, line]]
    d = here.find { |x| x.short == u.name }
    d ||= here.find { |x| x.short == "initialize" } || here.first if u.kind == "new"
    d ||= here.first if u.kind == "ref"
    # `alias to_a finish`: Sorbet names the method, and the alias is right too.
    if d.nil? && u.kind == "call"
      setter = u.name.end_with?("=")
      orig = here.find { |x| x.kind == "function" && x.short.end_with?("=") == setter }
      next "" unless orig
      also = BY_QUAL["#{orig.name.rpartition(".").first}.#{u.name}"].select { |x| x.kind == "function" }
      next "" if also.empty?
      next ([orig] + also).map { |x| "#{x.file}::#{x.name}" }.join("|")
    end
    next "" unless d
    # A helper written in a test block is that file's own.
    next "" if d.in_block && d.file != u.file
    d.kind == "class" ? "#{home(d.name, repo_of(u.file))}::#{d.name}" : "#{d.file}::#{d.name}"
  end.uniq
  return "outside" if places.all? { |p| p == "outside" }
  return "" if places.include?("")
  places.reject { |p| p == "outside" }.join("|")
end

bases = Set.new
File.open(File.join(OUT, "refs.tsv"), "w") do |out|
  USES.each_with_index do |u, i|
    m = meaning(u, answers[i])
    out.puts [u.file, u.line, u.col, u.name, u.kind, outer(u.file, u.line), m].join("\t")
    next unless u.base_of && m != "" && m != "outside"
    child = u.base_of.constant_path.slice.delete_prefix("::")
    d = BY_LINE[[u.file, u.base_of.constant_path.location.start_line]].find { |x| x.kind == "class" }
    m.split("|").each { |p| bases << "#{home(d.name, repo_of(u.file))}::#{d.name}\t#{p}" } if d
  end
end
File.write(File.join(OUT, "bases.tsv"), bases.to_a.sort.join("\n") + "\n")
known = USES.each_index.count { |i| (r = answers[i]) && !r.empty? }
$stderr.puts "#{known} of #{USES.size} uses have a definition"
