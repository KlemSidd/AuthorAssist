import json, os, sys, time

open("pid.txt", "w").write(str(os.getpid()))
tools = json.load(open(sys.argv[1], encoding="utf-8"))


def send(obj):
    sys.stdout.write(json.dumps(obj, separators=(",", ":")) + "\n")
    sys.stdout.flush()


for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method", "")
    if method in ("notifications/initialized", "notifications/cancelled"):
        continue
    if "id" not in msg:
        continue
    if method == "initialize":
        params = msg.get("params") or {}
        send({
            "jsonrpc": "2.0",
            "id": msg["id"],
            "result": {
                "protocolVersion": params.get("protocolVersion", "2025-11-25"),
                "capabilities": {"tools": {"listChanged": True}},
                "serverInfo": {"name": "fixture", "version": "0"},
            },
        })
    elif method == "ping":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {}})
    elif method == "tools/list":
        send({
            "jsonrpc": "2.0",
            "id": msg["id"],
            "result": {"tools": tools, "resultType": "complete"},
        })
        send({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"})
    elif method == "tools/call":
        name = (msg.get("params") or {}).get("name", "")
        with open("calls.log", "a") as handle:
            handle.write(name + "\n")
        if name == "slow":
            time.sleep(30)
            text = "late"
        elif name == "echo":
            text = ((msg.get("params") or {}).get("arguments") or {}).get("text", "")
        else:
            text = "no"
        send({
            "jsonrpc": "2.0",
            "id": msg["id"],
            "result": {
                "content": [{"type": "text", "text": text}],
                "isError": False,
                "resultType": "complete",
            },
        })
    else:
        send({"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32601, "message": "no"}})
