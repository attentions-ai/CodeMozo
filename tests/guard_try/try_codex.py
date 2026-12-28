"""Tries the password guard in a real Codex, and reads what would be sent to its model.

    python3 -I tests/guard_try/try_codex.py <codemozo> <codex> [--without-guard | --not-trusted]

It needs no account and no network: a stand-in on this computer takes the place of the model and asks
for one tool after the other. The home folder, the repository and the passwords are invented. It ends
with 1 when a value was sent that the guard says it hides.
"""
import http.server, json, os, re, shutil, subprocess, sys, tempfile, threading

VALUE = re.compile(r'harbor-\d+')
codemozo, codex = (os.path.abspath(p) for p in sys.argv[1:3])
folder = os.path.realpath(tempfile.mkdtemp(prefix='codemozo-try-'))
home, shop = folder + '/home', folder + '/shop/'
files = {'pay.py': 'API_KEY = "harbor-4472"\n\n\ndef pay(ship):\n    return ship\n', '.env': 'PORT=80\nDB_PASSWORD=harbor-5501\n'}
run = lambda command, **more: ('function_call', 'exec_command', {'cmd': command, **more})
patch = lambda lines: ('custom_tool_call', 'apply_patch', f'*** Begin Patch\n*** Update File: pay.py\n@@\n{lines}\n*** End Patch')
script = lambda command: ('custom_tool_call', 'exec', f"const r = await tools.exec_command({{cmd: '{command}'}}); text(r.output);")
# What the stand-in asks for: what it is, the tool with its input, and whether a value can be sent
lines = [
    ('cat', run('cat .env'), False),
    ('cat -n', run('cat -n pay.py .env'), False),
    ('grep', run('grep -rn harbor .'), False),
    ('a command that fails', run('cat pay.py; exit 3'), False),
    ('on the error output', run('cat .env >&2'), False),
    ('edit another line', patch('-    return ship\n+    return ship + 1'), False),
    ('a write that would lose the value', patch('-API_KEY = "harbor-4472"\n+API_KEY = "[hidden]"'), False),
    ('a slow command, while it runs', run('cat .env; sleep 2', yield_time_ms=600), True),
]
scripts = [('cat in a script', script('cat .env'), False), ('ls in a script', script('ls'), False)]


def session(model, steps):
    """One run of Codex, and the result of each step as its model gets it"""
    sent = []

    class Model(http.server.BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def answer(self, body, kind):
            self.send_response(200)
            self.send_header('content-type', kind)
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            self.answer(b'{"models": []}', 'application/json')

        def do_POST(self):
            given = json.loads(self.rfile.read(int(self.headers.get('content-length', 0))))
            sent.append(given.get('input', []))
            done = sum(str(i.get('type')).endswith('_output') for i in sent[-1])
            if done < len(steps):
                kind, name, asked = steps[done][1]
                item = {'type': kind, 'id': f'fc_{done}', 'call_id': f'call_{done}', 'name': name, 'status': 'completed'}
                item.update({'arguments': json.dumps(asked)} if kind == 'function_call' else {'input': asked})
            else:
                text = [{'type': 'output_text', 'text': 'done', 'annotations': []}]
                item = {'type': 'message', 'id': 'm', 'role': 'assistant', 'status': 'completed', 'content': text}
            use = {'input_tokens': 1, 'input_tokens_details': {'cached_tokens': 0}, 'output_tokens': 1, 'output_tokens_details': {'reasoning_tokens': 0}, 'total_tokens': 2}
            whole = {'id': f'r_{done}', 'object': 'response', 'status': 'completed', 'output': [item], 'usage': use}
            events = [('response.created', {'response': {**whole, 'status': 'in_progress', 'output': []}}),
                      ('response.output_item.done', {'output_index': 0, 'item': item}), ('response.completed', {'response': whole})]
            self.answer(''.join(f'event: {k}\ndata: {json.dumps({"type": k, **d})}\n\n' for k, d in events).encode(), 'text/event-stream')

    server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    provider = f'{{name="local", base_url="http://127.0.0.1:{server.server_port}/v1", env_key="STAND_IN_KEY", wire_api="responses"}}'
    trust = [] if '--not-trusted' in sys.argv else ['--dangerously-bypass-hook-trust']
    out = subprocess.run([codex, 'exec', '--skip-git-repo-check', '--sandbox', 'workspace-write', '-m', model, '-c', 'model_provider="local"',
                          '-c', f'model_providers.local={provider}', '-c', 'analytics.enabled=false', *trust, 'Look at the shop'],
                         cwd=shop, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
    server.shutdown()
    if not sent:
        sys.exit('nothing was sent: ' + out.stderr[-800:])
    results = {i['call_id']: json.dumps(i.get('output')) for i in sent[-1] if str(i.get('type')).endswith('_output')}
    return [(what, results.get(f'call_{n}'), can) for n, (what, _, can) in enumerate(steps)]


try:
    os.makedirs(shop)
    os.makedirs(home + '/.codex')
    for name, text in files.items():
        open(shop + name, 'w').write(text)
    env = {'PATH': '/usr/bin:/bin:/usr/sbin:/sbin', 'HOME': home, 'CODEX_HOME': home + '/.codex', 'STAND_IN_KEY': 'invented'}
    guard = [] if '--without-guard' in sys.argv else ['--guard']
    subprocess.run([codemozo, 'install', '--clients', 'codex', *guard], cwd=shop, env=env, check=True, capture_output=True)
    wrong = 0
    # The older models call each tool, and the newer ones call them from a script.
    for what, text, can in session('gpt-5.5', lines) + session('gpt-6.3-astra', scripts):
        values = sorted(set(VALUE.findall(text or '')))
        state = 'NOT RUN' if text is None or 'unsupported' in text else 'SENT ' + ' '.join(values) if values else 'hidden' if '[hidden]' in text else 'nothing sent'
        wrong += state == 'NOT RUN' or bool(values) and not can
        print(f'{what:<36} {state}{"  (known)" if values and can else ""}')
    kept = open(shop + 'pay.py').read()
    print('the value in the file:', 'kept' if 'harbor-4472' in kept else 'LOST')
    print('the edit of another line:', 'done' if 'ship + 1' in kept else 'NOT DONE')
    sys.exit(1 if wrong or 'harbor-4472' not in kept or 'ship + 1' not in kept else 0)
finally:
    shutil.rmtree(folder, ignore_errors=True)
