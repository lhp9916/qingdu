#!/usr/bin/env python3
"""Tiny Chrome DevTools Protocol client for QA of the QingDu WebView2 window.

Launch QingDu with:
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=<port> --remote-allow-origins=*"
Then connect to http://127.0.0.1:<port>/json.
"""
import json, time, urllib.request
from websockets.sync.client import connect


class CDP:
    def __init__(self, port=9222, timeout=10):
        self.port = port
        self.timeout = timeout
        self.ws = None
        self.msg_id = 0
        self.page = None
        deadline = time.time() + timeout
        while time.time() < deadline:
            try:
                targets = json.loads(urllib.request.urlopen(f"http://127.0.0.1:{port}/json", timeout=2).read())
                pages = [t for t in targets if t.get("type") == "page"]
                if pages:
                    self.page = pages[0]
                    break
            except Exception:
                pass
            time.sleep(0.2)
        if not self.page:
            raise RuntimeError("no page target on port %d" % port)
        self.ws = connect(self.page["webSocketDebuggerUrl"], max_size=64 * 1024 * 1024, open_timeout=5)
        self.send("Runtime.enable")
        self.send("Log.enable")

    def send(self, method, params=None):
        self.msg_id += 1
        mid = self.msg_id
        self.ws.send(json.dumps({"id": mid, "method": method, "params": params or {}}))
        while True:
            raw = self.ws.recv(timeout=30)
            msg = json.loads(raw)
            if msg.get("id") == mid:
                if "error" in msg:
                    raise RuntimeError(f"{method}: {msg['error']}")
                return msg.get("result", {})

    def eval(self, expression, await_promise=True):
        r = self.send("Runtime.evaluate", {
            "expression": expression,
            "awaitPromise": await_promise,
            "returnByValue": True,
            "userGesture": True,
        })
        if "exceptionDetails" in r:
            return {"__error": str(r["exceptionDetails"])}
        res = r.get("result", {})
        if res.get("subtype") == "error":
            return {"__error": res.get("description")}
        return res.get("value")

    def screenshot(self, path=None):
        import base64
        r = self.send("Page.captureScreenshot", {"format": "png"})
        data = base64.b64decode(r["data"])
        if path:
            with open(path, "wb") as f:
                f.write(data)
        return data

    def key(self, key, code=None, modifiers=0, text=None):
        """Dispatch a rawKeyDown+keyUp. modifiers: Alt=1, Ctrl=2, Meta=4, Shift=8"""
        code = code or key
        vk = ord(key.upper()) if len(key) == 1 else {"Enter": 13, "Escape": 27, "Tab": 9, "Backspace": 8}.get(key, 0)
        base = {"key": key, "code": code, "modifiers": modifiers, "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk}
        self.send("Input.dispatchKeyEvent", dict(base, type="rawKeyDown"))
        if text:
            self.send("Input.dispatchKeyEvent", {"type": "char", "key": key, "text": text, "modifiers": modifiers})
        self.send("Input.dispatchKeyEvent", dict(base, type="keyUp"))

    def click(self, x, y, button="left", click_count=1):
        for t in ("mousePressed", "mouseReleased"):
            self.send("Input.dispatchMouseEvent", {
                "type": t, "x": x, "y": y, "button": button,
                "clickCount": click_count, "buttons": 1 if t == "mousePressed" else 0,
            })

    def close(self):
        try:
            self.ws.close()
        except Exception:
            pass


if __name__ == "__main__":
    import sys
    c = CDP(port=int(sys.argv[1]) if len(sys.argv) > 1 else 9222)
    print("title:", c.eval("document.title"))
    print("url:", c.page["url"])
    c.close()
