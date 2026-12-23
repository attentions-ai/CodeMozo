/**
 * @file PowerScript, the language of PowerBuilder, as PowerBuilder writes it in .sr? files
 * @author Mortimer Gibbons <mkirchermeier@gmail.com> (first version), the CodeMozo authors
 * @license MIT
 */

/// <reference types="tree-sitter-cli/dsl" />
// @ts-check

// A word in any case: PowerScript does not care how a keyword is written.
const ci = (word) =>
  new RegExp(
    word
      .split("")
      .map((c) => (/[a-z]/i.test(c) ? `[${c.toLowerCase()}${c.toUpperCase()}]` : c))
      .join(""),
  );
// A keyword is a keyword only where the grammar expects one: elsewhere `type` or `create` is a name.
// tree-sitter cannot treat these as keywords of a word token, since names may hold `-`, `$`, `#` and
// `%`. A keyword wins over a name of the same length because `identifier` is the last rule, and a
// longer name wins over a keyword: `timerkind` is not `time`.
const kw = (word) => alias(ci(word), word);
const list = (rule) => seq(rule, repeat(seq(",", rule)));

const PREC = { or: 1, and: 2, not: 3, compare: 4, add: 5, mul: 6, pow: 7, unary: 8, create: 9, call: 10, member: 11 };

// Embedded SQL runs to its `;`, over several lines. `Close (w)` and `Open(w)` are calls, not SQL.
const SQL = [
  "select", "selectblob", "update", "updateblob", "insert", "delete", "declare", "fetch", "open",
  "close", "commit", "rollback", "connect", "disconnect", "execute", "prepare", "describe",
];

module.exports = grammar({
  name: "powerscript",

  externals: ($) => [$.block_comment],

  extras: ($) => [/[ \t\r\f\v\u00a0\ufeff]/, $.block_comment, $.line_comment, $.line_continuation, $.directive],

  rules: {
    source_file: ($) => repeat(choice($._t, $._top)),

    _top: ($) =>
      choice(
        $.export_header,
        $.forward_block,
        $.type_declaration,
        $.variables_block,
        $.prototypes_block,
        $.function_definition,
        $.event_definition,
        $.on_block,
        seq($.variable_declaration, $._t),
        $.binary_data,
      ),

    // The data of OLE controls, at the end of a window: not code
    binary_data: (_) => token(seq(ci("start of powerbuilder binary data section"), /(.|\n)*/)),

    // The end of a statement: a new line or `;`
    _t: (_) => choice(/\n/, ";"),

    export_header: (_) => token(seq("$PBExport", /[^\n]*/)),
    line_comment: (_) => token(seq("//", /[^\n]*/)),
    line_continuation: (_) => token(seq("&", /[ \t\r]*\n/)),

    // Conditional code, as `#IF DEFINED PBWEBFORM THEN`: both sides are read.
    directive: (_) => token(prec(3, seq("#", /[ \t]*/, choice(ci("if"), ci("elseif"), ci("else"), ci("end")), /[^\n]*/))),

    /* ---------- the parts of an object ---------- */

    forward_block: ($) =>
      seq(kw("forward"), $._t, repeat(choice($._t, $.type_declaration, seq($.variable_declaration, $._t))), kw("end"), kw("forward")),

    // `global type w_main from window`, or a control: `type cb_ok from commandbutton within w_main`
    type_declaration: ($) =>
      seq(
        optional(choice(kw("global"), kw("local"))),
        kw("type"),
        field("name", $.identifier),
        kw("from"),
        field("ancestor", $.class_name),
        optional(seq(kw("within"), field("parent", $.identifier))),
        repeat(choice(kw("autoinstantiate"), seq(kw("native"), $.string), seq(kw("descriptor"), $.string, "=", $.string))),
        $._t,
        repeat(choice($._t, seq($._type_member, $._t))),
        kw("end"),
        kw("type"),
      ),

    // `w_ancestor` or, for a control of an ancestor window, `w_ancestor`cb_ok`
    class_name: ($) => seq($.identifier, repeat(seq("`", $.identifier))),

    _type_member: ($) =>
      choice(
        $.variable_declaration,
        $.event_declaration,
        $.function_prototype,
        seq(kw("descriptor"), $.string, "=", $.string),
      ),

    // `event ue_save ( )`, `event type long ue_check (string as_name)` or `event ue_key pbm_keydown`
    event_declaration: ($) =>
      seq(
        optional($.access),
        kw("event"),
        optional(seq(kw("type"), field("returns", $._type))),
        field("name", $.identifier),
        optional(choice($.parameters, field("id", $.identifier))),
        optional(seq(kw("throws"), list($.identifier))),
      ),

    // `type variables`, `shared variables`, `global variables`
    variables_block: ($) =>
      seq(
        choice(kw("type"), kw("shared"), kw("global")),
        kw("variables"),
        $._t,
        repeat(choice($._t, seq(choice($.variable_declaration, $.access_label), $._t), $.sql_statement)),
        kw("end"),
        kw("variables"),
      ),
    access_label: ($) => seq($.access, ":"),

    // `forward prototypes` lists the functions of the object, `type prototypes` the outside ones
    prototypes_block: ($) =>
      seq(
        choice(kw("forward"), kw("type")),
        kw("prototypes"),
        $._t,
        repeat(choice($._t, seq(choice($.function_prototype, $.access_label), $._t))),
        kw("end"),
        kw("prototypes"),
      ),

    function_prototype: ($) =>
      seq($._function_header, repeat(choice(seq(kw("library"), $.string), seq(kw("alias"), kw("for"), $.string), kw("rpcfunc"), kw("system")))),

    _function_header: ($) =>
      seq(
        optional($.access),
        choice(seq(kw("function"), field("returns", $._type)), kw("subroutine")),
        field("name", $.identifier),
        $.parameters,
        optional(seq(kw("throws"), list($.identifier))),
      ),

    function_definition: ($) =>
      seq($._function_header, $._t, optional($.body), kw("end"), choice(kw("function"), kw("subroutine"))),

    // `event clicked;`, `event pfc_save (ref long al_rows);`, `event type long ue_check ();`, or the
    // event of a control of the ancestor: `event cb_ok::clicked;`
    event_definition: ($) =>
      seq(
        optional($.access),
        kw("event"),
        optional(seq(kw("type"), field("returns", $._type))),
        optional(seq(field("control", $.identifier), "::")),
        field("name", $.identifier),
        optional($.parameters),
        optional(seq(kw("throws"), list($.identifier))),
        $._t,
        optional($.body),
        kw("end"),
        kw("event"),
      ),

    // `on w_main.create` ... `end on`
    on_block: ($) =>
      seq(
        kw("on"),
        optional(seq(field("object", $.identifier), ".")),
        field("name", $.identifier),
        $._t,
        optional($.body),
        kw("end"),
        kw("on"),
      ),

    parameters: ($) => seq("(", optional(list($.parameter)), ")"),
    parameter: ($) =>
      seq(
        repeat(choice(kw("ref"), kw("readonly"))),
        field("type", $._type),
        field("name", $.identifier),
        optional($.dimensions),
      ),

    access: (_) =>
      choice(
        ...["public", "private", "protected", "protectedread", "protectedwrite", "privateread", "privatewrite", "systemread", "systemwrite", "global"].map(kw),
      ),

    /* ---------- types and declarations ---------- */

    _type: ($) => seq(choice($.primitive_type, $.user_type), optional($.precision)),
    user_type: ($) => $.identifier,
    precision: ($) => seq("{", $.number, optional(seq(",", $.number)), "}"),
    primitive_type: (_) =>
      choice(
        ...[
          "any", "blob", "boolean", "byte", "char", "character", "date", "datetime", "decimal", "dec",
          "double", "integer", "int", "longlong", "long", "longptr", "real", "string", "time",
          "unsignedinteger", "unsignedint", "uint", "unsignedlong", "ulong",
        ].map(kw),
      ),

    // `n_cst_order inv_order`, `constant long LC_MAX = 10`, `string is_names[] = {"a", "b"}`
    variable_declaration: ($) =>
      seq(
        optional($.access),
        optional(kw("constant")),
        field("type", $._type),
        list($.declarator),
      ),
    declarator: ($) =>
      seq(field("name", $.identifier), optional($.dimensions), optional(seq("=", field("value", $._expression)))),
    dimensions: ($) => seq("[", optional(list(seq($._expression, optional(seq(kw("to"), $._expression))))), "]"),

    /* ---------- statements ---------- */

    body: ($) => prec.right(repeat1(choice($._t, seq(choice($._statement, $.variable_declaration), $._t), $.sql_statement))),

    _statement: ($) =>
      choice(
        $._simple_statement,
        $.if_statement,
        $.for_statement,
        $.do_statement,
        $.choose_statement,
        $.try_statement,
        $.label,
      ),

    // A statement that may follow `then` on the same line
    _simple_statement: ($) =>
      choice(
        $.assignment,
        $.increment,
        $.expression_statement,
        $.return_statement,
        $.call_statement,
        $.destroy_statement,
        $.throw_statement,
        $.goto_statement,
        $.exit_statement,
        $.continue_statement,
        $.halt_statement,
      ),

    // A statement that only names something, as `of_save()`, `dw_1.Retrieve()` or `this.event ue_x()`
    expression_statement: ($) => $._primary,

    assignment: ($) =>
      seq(
        field("left", $._primary),
        field("operator", choice("=", "+=", "-=", "*=", "/=", "^=")),
        field("right", $._expression),
      ),
    increment: ($) => seq(field("target", $._primary), choice("++", "--")),

    return_statement: ($) => prec.right(seq(kw("return"), optional($._expression))),
    exit_statement: (_) => kw("exit"),
    continue_statement: (_) => kw("continue"),
    halt_statement: (_) => prec.right(seq(kw("halt"), optional(kw("close")))),
    goto_statement: ($) => seq(kw("goto"), $.identifier),
    label: ($) => seq($.identifier, ":"),
    throw_statement: ($) => seq(kw("throw"), $._expression),
    destroy_statement: ($) => seq(kw("destroy"), $._expression),

    // `call super::clicked` or `call w_ancestor`cb_ok::clicked`
    call_statement: ($) =>
      seq(kw("call"), field("ancestor", choice($.super, $.class_name)), "::", field("name", $.identifier)),

    if_statement: ($) =>
      choice(
        seq(
          kw("if"),
          field("condition", $._expression),
          kw("then"),
          $._t,
          optional($.body),
          repeat($.elseif_clause),
          optional($.else_clause),
          kw("end"),
          kw("if"),
        ),
        prec.right(
          seq(
            kw("if"),
            field("condition", $._expression),
            kw("then"),
            $._simple_statement,
            optional(seq(kw("else"), $._simple_statement)),
          ),
        ),
      ),
    elseif_clause: ($) => prec.right(seq(kw("elseif"), field("condition", $._expression), kw("then"), optional($.body))),
    else_clause: ($) => prec.right(seq(kw("else"), optional($.body))),

    for_statement: ($) =>
      seq(
        kw("for"),
        field("variable", $._primary),
        "=",
        field("start", $._expression),
        kw("to"),
        field("end", $._expression),
        optional(seq(kw("step"), field("step", $._expression))),
        $._t,
        optional($.body),
        choice(kw("next"), seq(kw("end"), kw("for"))),
      ),

    do_statement: ($) =>
      choice(
        seq(kw("do"), choice(kw("while"), kw("until")), field("condition", $._expression), $._t, optional($.body), kw("loop")),
        seq(kw("do"), $._t, optional($.body), kw("loop"), choice(kw("while"), kw("until")), field("condition", $._expression)),
      ),

    choose_statement: ($) =>
      seq(
        kw("choose"),
        kw("case"),
        field("value", $._expression),
        $._t,
        repeat(choice($._t, $.case_clause)),
        kw("end"),
        kw("choose"),
      ),
    case_clause: ($) =>
      prec.right(seq(kw("case"), choice(kw("else"), list($._case_value)), $._t, optional($.body))),
    _case_value: ($) =>
      choice(
        $._expression,
        seq($._expression, kw("to"), $._expression),
        seq(kw("is"), choice("=", "<>", "<", ">", "<=", ">="), $._expression),
      ),

    try_statement: ($) =>
      seq(kw("try"), optional($.body), repeat($.catch_clause), optional($.finally_clause), kw("end"), kw("try")),
    catch_clause: ($) =>
      prec.right(seq(kw("catch"), "(", field("type", $._type), field("name", $.identifier), ")", optional($.body))),
    finally_clause: ($) => prec.right(seq(kw("finally"), optional($.body))),

    sql_statement: (_) =>
      token(prec(1, seq(choice(...SQL.map(ci)), choice(";", seq(/[ \t\r\n]+[^(;\s]/, /[^;]*/, ";"))))),

    /* ---------- expressions ---------- */

    _expression: ($) =>
      choice($._primary, $.binary_expression, $.unary_expression, $.not_expression, $.create_expression),

    binary_expression: ($) =>
      choice(
        ...[
          ["or", PREC.or],
          ["and", PREC.and],
          ["=", PREC.compare],
          ["<>", PREC.compare],
          ["<", PREC.compare],
          [">", PREC.compare],
          ["<=", PREC.compare],
          [">=", PREC.compare],
          ["+", PREC.add],
          ["-", PREC.add],
          ["*", PREC.mul],
          ["/", PREC.mul],
          ["^", PREC.pow],
        ].map(([op, p]) =>
          prec.left(
            p,
            seq(
              field("left", $._expression),
              field("operator", /[a-z]/.test(op) ? kw(op) : op),
              field("right", $._expression),
            ),
          ),
        ),
      ),
    unary_expression: ($) => prec(PREC.unary, seq(choice("-", "+"), $._expression)),
    not_expression: ($) => prec.right(PREC.not, seq(kw("not"), $._expression)),

    // `create n_cst_order` or `create using ls_class`
    create_expression: ($) =>
      prec.right(PREC.create, seq(kw("create"), choice(field("class", $.identifier), seq(kw("using"), field("name", $._expression))))),

    _primary: ($) =>
      choice(
        $.identifier,
        $.number,
        $.string,
        $.boolean,
        $.enum_value,
        $.date,
        $.time,
        $.this,
        $.parent,
        $.super,
        $.parenthesized_expression,
        $.array,
        $.member_expression,
        $.index_expression,
        $.call_expression,
        $.ancestor_call,
      ),

    this: (_) => kw("this"),
    parent: (_) => kw("parent"),
    super: (_) => kw("super"),
    boolean: (_) => choice(kw("true"), kw("false")),
    enum_value: (_) => token(prec(1, /[\p{L}_][\p{L}\p{N}_\-$#%]*!/)),
    number: (_) => token(choice(/\d+(\.\d*)?([eE][+-]?\d+)?/, /\.\d+([eE][+-]?\d+)?/)),
    date: (_) => token(prec(2, /\d{4}-\d{1,2}-\d{1,2}/)),
    time: (_) => token(prec(2, /\d{1,2}:\d{2}(:\d{2}(\.\d+)?)?/)),
    // A string may go on over lines that end with `&`
    string: (_) => token(choice(seq('"', /([^"~\n]|~[^\n]|&[ \t\r]*\n)*/, '"'), seq("'", /([^'~\n]|~[^\n]|&[ \t\r]*\n)*/, "'"))),
    parenthesized_expression: ($) => seq("(", $._expression, ")"),
    array: ($) => seq("{", optional(list($._expression)), "}"),

    member_expression: ($) => prec.left(PREC.member, seq(field("object", $._primary), ".", field("name", $.identifier))),
    index_expression: ($) =>
      prec.left(PREC.member, seq(field("object", $._primary), "[", optional(list($._expression)), "]")),

    // `of_save()`, `dw_1.Retrieve()`, `this.event ue_check()`, `lw.dynamic event pfc_x(this)` or
    // `this.post function of_x()`
    call_expression: ($) =>
      prec.left(
        PREC.call,
        seq(
          optional(seq(field("object", $._primary), ".")),
          repeat($.call_kind),
          field("name", $.identifier),
          $.arguments,
        ),
      ),
    call_kind: (_) => choice(...["function", "event", "static", "dynamic", "trigger", "post"].map(kw)),

    // `super::of_save()`, `w_ancestor::of_save()`, `super::event clicked()`, or `::Clipboard(x)`, which
    // calls the global function and not the object's own
    ancestor_call: ($) =>
      prec.left(
        PREC.call,
        seq(optional(field("ancestor", choice($.super, $.class_name))), "::", repeat($.call_kind), field("name", $.identifier), optional($.arguments)),
      ),

    arguments: ($) => seq("(", optional(list(seq(optional(kw("ref")), $._expression))), ")"),

    // Last, so that a keyword of the same length wins: see `kw`
    identifier: (_) => /[\p{L}_#][\p{L}\p{N}_\-$#%]*/,
  },
});
