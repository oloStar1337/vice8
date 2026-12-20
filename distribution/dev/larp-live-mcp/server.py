#!/usr/bin/env python3
"""Lightweight MCP server (stdio JSON-RPC 2.0) bridging Antigravity to vice8.exe's localhost TCP bridge."""

import json
import os
import socket
import sys
from typing import Any, Dict, List, Optional, Tuple

HOST = "127.0.0.1"
def bridge_port(env):
    raw = (env.get("VICE8_LIVE_BRIDGE_PORT") or env.get("LARP_LIVE_BRIDGE_PORT") or "").strip()
    if raw.isascii() and raw.isdecimal() and len(raw) <= 5 and 0 < int(raw) <= 65535:
        return int(raw)
    return 47399


PORT = bridge_port(os.environ)
TIMEOUT_SEC = 2.5
PROTOCOL_VERSION = "2024-11-05"

TOOLS: List[Dict[str, Any]] = [
    {
        "name": "larp_diagnose",
        "description": "Read live performance signals and likely limiter with Russian advice. No settings changes.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
    {
        "name": "larp_ping",
        "description": "Check if GTA VI (vice8.exe) is running and whether the live settings manager is ready.",
        "inputSchema": {
            "type": "object",
            "properties": {},
            "additionalProperties": False,
        },
    },
    {
        "name": "larp_status",
        "description": "Read live GPU/FPS/VRAM telemetry from the running game: FPS, frame_ms, prep_ms, draws, card_busy_pct, Dedicated/Shared VRAM, pool sizes, pressure level, FG & upscaler status.",
        "inputSchema": {
            "type": "object",
            "properties": {},
            "additionalProperties": False,
        },
    },
    {
        "name": "larp_list_settings",
        "description": "List game/runner graphics settings with current running value, file value, valid choices, and whether each changes live ('now'/'reset') or at next start ('start').",
        "inputSchema": {
            "type": "object",
            "properties": {
                "page": {
                    "type": "string",
                    "enum": ["all", "picture", "untested"],
                    "description": "Filter by settings page (default: all).",
                },
                "live_only": {
                    "type": "boolean",
                    "description": "If true, return only settings that apply immediately without restarting.",
                },
                "query": {
                    "type": "string",
                    "description": "Optional case-insensitive substring filter on key or label.",
                },
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "larp_get_setting",
        "description": "Get details, current value, and allowed choices for a single setting key.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "key": {
                    "type": "string",
                    "description": "Setting key (e.g. frame_generation, upscaler_mode, lod_scale, frame_rate).",
                }
            },
            "required": ["key"],
            "additionalProperties": False,
        },
    },
    {
        "name": "larp_set_setting",
        "description": "Change a game/runner setting live inside the running vice8.exe (and optionally persist to settings.ini). Includes built-in RDNA 2 #414 safety guard.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "key": {
                    "type": "string",
                    "description": "Setting key (canonical or legacy alias like lod_scale).",
                },
                "value": {
                    "type": "string",
                    "description": "Target value text (e.g. 'on', 'off', 'quality', 'medium', '0.5', 'default').",
                },
                "save": {
                    "type": "boolean",
                    "description": "Persist change to active settings.ini (default: true).",
                },
                "force": {
                    "type": "boolean",
                    "description": "Bypass RDNA 2 #414 guard against texture flickering (default: false).",
                },
            },
            "required": ["key", "value"],
            "additionalProperties": False,
        },
    },
    {
        "name": "larp_set_batch",
        "description": "Apply multiple settings in one call cleanly (e.g. switch presets or tune FG + Anti-Lag 2 + sharpening together).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "changes": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "key": {"type": "string"},
                            "value": {"type": "string"},
                        },
                        "required": ["key", "value"],
                        "additionalProperties": False,
                    },
                    "minItems": 1,
                },
                "save": {
                    "type": "boolean",
                    "description": "Persist changes to active settings.ini (default: true).",
                },
                "force": {
                    "type": "boolean",
                    "description": "Bypass RDNA 2 #414 guard (default: false).",
                },
            },
            "required": ["changes"],
            "additionalProperties": False,
        },
    },
    {
        "name": "larp_overlay",
        "description": "Control the in-game F9 performance panel ('off'|'small'|'medium') or show/hide a top-center notification banner.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "perf_overlay": {
                    "type": "string",
                    "enum": ["off", "small", "medium"],
                    "description": "Switch the F9 performance overlay size live.",
                },
                "notice_title": {
                    "type": "string",
                    "description": "Short title for an in-game notice banner (empty string hides the notice).",
                },
                "notice_detail": {
                    "type": "string",
                    "description": "Detail line under notice_title.",
                },
            },
            "additionalProperties": False,
        },
    },
]


def _sanitize_field(s: str) -> str:
    return s.replace("\t", " ").replace("\r", " ").replace("\n", " ").strip()


def bridge_call(command_line: str) -> Dict[str, Any]:
    """Send a single newline-delimited command to vice8.exe's localhost bridge."""
    try:
        with socket.create_connection((HOST, PORT), timeout=TIMEOUT_SEC) as sock:
            sock.settimeout(TIMEOUT_SEC)
            sock.sendall((command_line + "\n").encode("utf-8"))
            chunks: List[bytes] = []
            while True:
                data = sock.recv(65536)
                if not data:
                    break
                chunks.append(data)
                if b"\n" in data:
                    break
        raw = b"".join(chunks).decode("utf-8", errors="replace").splitlines()[0]
        return json.loads(raw)
    except OSError as exc:
        return {
            "ok": False,
            "error": f"vice8.exe live bridge not reachable on {HOST}:{PORT} ({exc}). Start the game via vice8\\vice8-launcher.exe first.",
        }
    except Exception as exc:
        return {"ok": False, "error": f"bridge protocol error: {exc}"}


def handle_tool(name: str, args: Dict[str, Any]) -> Tuple[Dict[str, Any], bool]:
    if name == "larp_diagnose":
        from advisor import commit_free, describe
        sample = bridge_call("STATUS")
        if not sample.get("ok"):
            return sample, True
        rate = bridge_call("GET\tframe_rate")
        value = str(rate.get("setting", {}).get("running", ""))
        sample["commit_free_mb"] = commit_free()
        return describe(sample, int(value) if value.isdigit() else None), False
    if name == "larp_ping":
        res = bridge_call("PING")
        return res, not res.get("ok", False)

    if name == "larp_status":
        res = bridge_call("STATUS")
        return res, not res.get("ok", False)

    if name == "larp_list_settings":
        res = bridge_call("LIST")
        if not res.get("ok", False):
            return res, True
        items = res.get("settings", [])
        page = args.get("page", "all")
        live_only = bool(args.get("live_only", False))
        query = str(args.get("query", "")).strip().lower()
        filtered = []
        for item in items:
            if page != "all" and item.get("page") != page:
                continue
            if live_only and item.get("when") not in ("now", "reset"):
                continue
            if query and query not in item.get("key", "").lower() and query not in item.get("label", "").lower():
                continue
            filtered.append(item)
        return {"ok": True, "live": res.get("live"), "count": len(filtered), "settings": filtered}, False

    if name == "larp_get_setting":
        key = _sanitize_field(str(args.get("key", "")))
        if not key:
            return {"ok": False, "error": "key is required"}, True
        res = bridge_call(f"GET\t{key}")
        return res, not res.get("ok", False)

    if name == "larp_set_setting":
        key = _sanitize_field(str(args.get("key", "")))
        value = _sanitize_field(str(args.get("value", "")))
        save_flag = "1" if args.get("save", True) else "0"
        force_flag = "1" if args.get("force", False) else "0"
        if not key or not value:
            return {"ok": False, "error": "key and value are required"}, True
        res = bridge_call(f"SET\t{key}\t{value}\t{save_flag}\t{force_flag}")
        return res, not res.get("ok", False)

    if name == "larp_set_batch":
        changes = args.get("changes") or []
        if not isinstance(changes, list) or not changes:
            return {"ok": False, "error": "changes must be a non-empty list"}, True
        save_flag = "1" if args.get("save", True) else "0"
        force_flag = "1" if args.get("force", False) else "0"
        results = []
        all_ok = True
        for item in changes:
            key = _sanitize_field(str(item.get("key", "")))
            value = _sanitize_field(str(item.get("value", "")))
            res = bridge_call(f"SET\t{key}\t{value}\t{save_flag}\t{force_flag}")
            if not res.get("ok", False):
                all_ok = False
            results.append(res)
        return {"ok": all_ok, "results": results}, not all_ok

    if name == "larp_overlay":
        outputs: Dict[str, Any] = {"ok": True}
        has_err = False
        if "perf_overlay" in args and args["perf_overlay"] is not None:
            r = bridge_call(f"PERF_OVERLAY\t{_sanitize_field(str(args['perf_overlay']))}")
            outputs["perf_overlay"] = r
            if not r.get("ok", False):
                has_err = True
        if "notice_title" in args and args["notice_title"] is not None:
            title = _sanitize_field(str(args["notice_title"]))
            if not title:
                r = bridge_call("HIDE_NOTICE")
            else:
                detail = _sanitize_field(str(args.get("notice_detail", "")))
                r = bridge_call(f"NOTICE\t{title}\t{detail}")
            outputs["notice"] = r
            if not r.get("ok", False):
                has_err = True
        if len(outputs) == 1:
            return {"ok": False, "error": "specify perf_overlay and/or notice_title"}, True
        outputs["ok"] = not has_err
        return outputs, has_err

    return {"ok": False, "error": f"unknown tool `{name}`"}, True


def read_message() -> Optional[Tuple[Dict[str, Any], str]]:
    """Read one JSON-RPC message over stdio (supports newline-delimited JSON and Content-Length framing)."""
    while True:
        raw = sys.stdin.buffer.readline()
        if not raw:
            return None
        stripped = raw.strip()
        if not stripped:
            continue
        if stripped.lower().startswith(b"content-length:"):
            length = int(stripped.split(b":", 1)[1].strip())
            while True:
                hdr = sys.stdin.buffer.readline()
                if not hdr or hdr in (b"\r\n", b"\n"):
                    break
            body = sys.stdin.buffer.read(length)
            if not body:
                return None
            return json.loads(body.decode("utf-8")), "lsp"
        return json.loads(stripped.decode("utf-8")), "line"


def write_message(payload: Dict[str, Any], framing: str) -> None:
    encoded = json.dumps(payload, ensure_ascii=False).encode("utf-8")
    if framing == "lsp":
        header = f"Content-Length: {len(encoded)}\r\n\r\n".encode("ascii")
        sys.stdout.buffer.write(header + encoded)
    else:
        sys.stdout.buffer.write(encoded + b"\n")
    sys.stdout.buffer.flush()


def main() -> int:
    while True:
        msg_pair = read_message()
        if msg_pair is None:
            return 0
        msg, framing = msg_pair
        msg_id = msg.get("id")
        method = msg.get("method", "")
        params = msg.get("params") or {}

        if msg_id is None:
            # Notification (e.g. notifications/initialized, notifications/cancelled)
            continue

        if method == "initialize":
            result = {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {"tools": {"listChanged": False}},
                "serverInfo": {"name": "larp-live", "version": "1.0.0"},
            }
            write_message({"jsonrpc": "2.0", "id": msg_id, "result": result}, framing)
        elif method == "ping":
            write_message({"jsonrpc": "2.0", "id": msg_id, "result": {}}, framing)
        elif method == "tools/list":
            write_message({"jsonrpc": "2.0", "id": msg_id, "result": {"tools": TOOLS}}, framing)
        elif method == "tools/call":
            tool_name = params.get("name", "")
            tool_args = params.get("arguments") or {}
            data, is_error = handle_tool(tool_name, tool_args)
            result = {
                "content": [{"type": "text", "text": json.dumps(data, ensure_ascii=False, indent=2)}],
                "isError": is_error,
            }
            write_message({"jsonrpc": "2.0", "id": msg_id, "result": result}, framing)
        else:
            write_message(
                {
                    "jsonrpc": "2.0",
                    "id": msg_id,
                    "error": {"code": -32601, "message": f"Method not found: {method}"},
                },
                framing,
            )


if __name__ == "__main__":
    raise SystemExit(main())
