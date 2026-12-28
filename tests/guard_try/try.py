"""Tries the password guard in a real Claude Code, and reads what would be sent to its model.

    python3 -I tests/guard_try/try.py <codemozo> <claude> [--without-guard]

It needs no key and no network: a stand-in on this computer takes the place of the model and asks for
one tool after the other. The home folder, the repository and the passwords are invented. It ends
with 1 when a value was sent that the guard says it hides.
"""
import http.server, json, os, re, shutil, subprocess, sys, tempfile, threading

VALUE = re.compile(r'harbor-\d+')
codemozo, claude = (os.path.abspath(p) for p in sys.argv[1:3])
folder = os.path.realpath(tempfile.mkdtemp(prefix='codemozo-try-'))
shop = folder + '/shop/'
files = {
    'pay.py': 'API_KEY = "harbor-4472"\n\n\ndef pay(ship):\n    return ship\n',
    '.env': 'PORT=80\nDB_PASSWORD=harbor-5501\n',
    'quay.py': 'TOKEN = "harbor-6601"\n',
    'note.py': 'SECRET = "harbor-7701"\n',
    'app.yml': 'user: crew\npassword: harbor-8801\n',
    'a.ipynb': json.dumps({'cells': [{'cell_type': 'code', 'id': 'c1', 'metadata': {}, 'execution_count': 1, 'source': ['TOKEN = "harbor-8802"'],
                                      'outputs': [{'output_type': 'stream', 'name': 'stdout', 'text': ['DB_PASSWORD=harbor-8803']}]}],
                           'metadata': {'language_info': {'name': 'python'}}, 'nbformat': 4, 'nbformat_minor': 5}),
}
run = lambda command: ('Bash', {'command': command, 'description': 'x'})
# What the stand-in asks for: what it is, the tool with its input, and whether a value can be sent
steps = [
    ('read a file', ('Read', {'file_path': shop + 'pay.py'}), False),
    ('read a part of a file', ('Read', {'file_path': shop + '.env', 'offset': 2, 'limit': 1}), False),
    ('cat', run('cat .env'), False),
    ('cat -n', run('cat -n quay.py .env'), False),
    ('the search tool', ('Grep', {'pattern': 'harbor', 'path': shop, 'output_mode': 'content', '-n': True}), False),
    ('the search tool in one file', ('Grep', {'pattern': 'password', 'path': shop + 'app.yml', 'output_mode': 'content', '-n': True}), False),
    ('a notebook', ('Read', {'file_path': shop + 'a.ipynb'}), False),
    ('files with no name in the command', run('head -20 *'), False),
    ('grep', run('grep -rn harbor .'), False),
    ('a variable', run('set -a; . ./.env; env | grep PASSWORD'), False),
    ('on the error output', run('cat quay.py >&2'), False),
    ('edit another line', ('Edit', {'file_path': shop + 'pay.py', 'old_string': 'return ship', 'new_string': 'return ship + 1'}), False),
    ('git diff', run("sed -i.bak 's/4472/4473/' pay.py; git diff"), False),
    ('git diff with colours', run('git diff --color=always'), False),
    ('a write that would lose the value', ('Write', {'file_path': shop + 'pay.py', 'content': 'API_KEY = "[hidden]"\n'}), False),
    ('a command that fails', run('cat quay.py; exit 3'), True),
]
sent = []


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def answer(self, body, kind='application/json'):
        self.send_response(200)
        self.send_header('content-type', kind)
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self.answer(b'{}')

    do_HEAD = do_GET

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get('content-length', 0))) or b'{}')
        if 'messages' not in self.path or 'count' in self.path:
            return self.answer(b'{"input_tokens":10}')
        parts = [p for m in body['messages'] if isinstance(m['content'], list) for p in m['content']]
        done = sum(p.get('type') == 'tool_result' for p in parts)
        if body.get('tools'):
            sent.append(body['messages'])
        if body.get('tools') and done < len(steps):
            name, given = steps[done][1]
            block = {'type': 'tool_use', 'id': f'toolu_{done:02}', 'name': name, 'input': {}}
            delta, stop = {'type': 'input_json_delta', 'partial_json': json.dumps(given)}, 'tool_use'
        else:
            block, delta, stop = {'type': 'text', 'text': ''}, {'type': 'text_delta', 'text': 'done'}, 'end_turn'
        message = {'id': f'msg_{done}', 'type': 'message', 'role': 'assistant', 'model': body.get('model'), 'content': [],
                   'stop_reason': None, 'stop_sequence': None, 'usage': {'input_tokens': 10, 'output_tokens': 1}}
        if not body.get('stream'):
            return self.answer(json.dumps({**message, 'content': [{'type': 'text', 'text': 'done'}], 'stop_reason': 'end_turn'}).encode())
        events = [('message_start', {'message': message}), ('content_block_start', {'index': 0, 'content_block': block}),
                  ('content_block_delta', {'index': 0, 'delta': delta}), ('content_block_stop', {'index': 0}),
                  ('message_delta', {'delta': {'stop_reason': stop, 'stop_sequence': None}, 'usage': {'output_tokens': 5}}), ('message_stop', {})]
        self.answer(''.join(f'event: {k}\ndata: {json.dumps({"type": k, **d})}\n\n' for k, d in events).encode(), 'text/event-stream')


try:
    os.makedirs(shop)
    os.makedirs(folder + '/home')
    for name, text in files.items():
        open(shop + name, 'w').write(text)
    server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = {'PATH': os.environ['PATH'], 'HOME': folder + '/home', 'ANTHROPIC_API_KEY': 'invented',
           'ANTHROPIC_BASE_URL': f'http://127.0.0.1:{server.server_port}', 'CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC': '1',
           'GIT_CONFIG_GLOBAL': '/dev/null', 'CLAUDE_CONFIG_DIR': folder + '/home/.claude'}
    git = ['git', '-c', 'user.name=x', '-c', 'user.email=x@example.com']
    for command in (['init', '-q'], ['add', '-A'], ['commit', '-qm', 'x']):
        subprocess.run(git + command, cwd=shop, env=env, check=True)
    guard = [] if '--without-guard' in sys.argv else ['--guard']
    subprocess.run([codemozo, 'install', '--clients', 'claude-code', *guard], cwd=shop, env=env, check=True, capture_output=True)
    out = subprocess.run([claude, '-p', 'Look at @note.py', '--allowedTools', 'Read,Bash,Edit,Grep,Write', '--output-format', 'stream-json', '--verbose'],
                         cwd=shop, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=90)
    last = max(sent, key=lambda m: len(json.dumps(m)), default=None)
    if last is None:
        sys.exit('nothing was sent: ' + out.stdout[-500:] + out.stderr[-500:])
    results, rest = {}, []
    for message in last:
        for part in message['content'] if isinstance(message['content'], list) else [message['content']]:
            if isinstance(part, dict) and part.get('type') == 'tool_result':
                results[part['tool_use_id']] = json.dumps(part['content'])
            else:
                rest.append(json.dumps(part))
    wrong = 0
    # Claude Code itself tells its model the new lines of a file that changed after it was read.
    changed = [t for t in rest if 'changed on disk' in t]
    rows = [('a file named with @ in the prompt', ' '.join(t for t in rest if t not in changed), False)]
    rows += [(what, results.get(f'toolu_{i:02}'), can) for i, (what, _, can) in enumerate(steps)]
    rows.append(('a file that changed after it was read', ' '.join(changed), True))
    for what, text, can in rows:
        values = sorted(set(VALUE.findall(text or '')))
        state = 'NOT RUN' if text is None else 'SENT ' + ' '.join(values) if values else 'hidden' if '[hidden]' in text else 'nothing sent'
        wrong += text is None or bool(values) and not can
        print(f'{what:<38} {state}{"  (known)" if values and can else ""}')
    kept = open(shop + 'pay.py').read()
    print('the value in the file:', 'kept' if 'harbor-4473' in kept else 'LOST')
    sys.exit(1 if wrong or 'harbor-4473' not in kept else 0)
finally:
    shutil.rmtree(folder, ignore_errors=True)
