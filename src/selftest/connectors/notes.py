"""An MCP server on stdin and stdout that keeps one note while it runs."""

import json
import sys

note = "Milk"


def tool(name, title, about, required, properties):
    schema = {"type": "object", "required": required, "properties": properties}
    return {"name": name, "title": title, "description": about, "inputSchema": schema}


TOOLS = [
    tool(
        "read_note",
        "Notiz lesen",
        "Reads the note",
        ["list"],
        {
            "list": {"enum": ["shopping", "work"], "description": "Which list to read"},
            "limit": {"type": "integer", "description": "How many lines at most"},
        },
    ),
    tool(
        "write_note",
        "Notiz schreiben",
        "Replaces the note",
        ["text", "list"],
        {
            "text": {"type": "string", "description": "What to write"},
            "list": {"type": "string", "description": "The list it goes to"},
            "urgent": {"type": "boolean"},
            "tags": {"type": "array", "items": {"type": "string"}, "description": "Words to find it by"},
            "extra": {"type": "object", "description": "What else belongs to it"},
        },
    ),
]

for line in sys.stdin:
    asked = json.loads(line)
    if "id" not in asked:
        continue
    method, params = asked.get("method"), asked.get("params") or {}
    if method == "initialize":
        info = {"name": "notes", "version": "1"}
        result = {
            "protocolVersion": params.get("protocolVersion"),
            "capabilities": {"tools": {}},
            "serverInfo": info,
        }
    elif method == "tools/list":
        result = {"tools": TOOLS}
    else:
        result = {"content": [{"type": "text", "text": note}]}
    print(json.dumps({"jsonrpc": "2.0", "id": asked["id"], "result": result}), flush=True)
