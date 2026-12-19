#!/usr/bin/env python3
"""Generate the signed update.json manifest for a QingDu release.

Usage: python scripts/make_update_manifest.py --version 0.1.6 --tag v0.1.6 --dist dist --out dist/update.json
Requires PyNaCl (pip install pynacl) and env UPDATE_SIGNING_KEY = hex Ed25519 seed.
The manifest payload is Ed25519-signed; qingdu.exe verifies it with the embedded public key.
"""
import argparse, base64, glob, hashlib, io, json, os, sys

def find_one(dist, pattern):
    hits = sorted(glob.glob(os.path.join(dist, pattern)))
    if not hits:
        sys.exit("no file matching %s in %s" % (pattern, dist))
    return hits[-1]

def file_info(path, tag, base_url=None, owner_repo="lhp9916/qingdu"):
    name = os.path.basename(path)
    data = open(path, "rb").read()
    url = "%s/%s" % (base_url.rstrip("/"), name) if base_url else "https://github.com/%s/releases/download/%s/%s" % (owner_repo, tag, name)
    return {
        "name": name,
        "size": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
        "url": url,
    }

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", required=True)
    ap.add_argument("--tag", required=True)
    ap.add_argument("--dist", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--notes-url", default="")
    ap.add_argument("--base-url", default="", help="override asset URL base (for local testing)")
    args = ap.parse_args()

    setup = find_one(args.dist, "QingDu-Setup-%s-*.exe" % args.version)
    portable = find_one(args.dist, "QingDu-Portable-%s-*.zip" % args.version)
    manifest = {
        "version": args.version,
        "tag": args.tag,
        "publishedAt": __import__("datetime").datetime.now(__import__("datetime").timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "notesUrl": args.notes_url or ("https://github.com/lhp9916/qingdu/releases/tag/%s" % args.tag),
        "assets": {
            "setup": file_info(setup, args.tag, args.base_url or None),
            "portable": file_info(portable, args.tag, args.base_url or None),
        },
    }
    payload = json.dumps(manifest, separators=(",", ":"), ensure_ascii=False).encode("utf-8")

    seed_hex = os.environ.get("UPDATE_SIGNING_KEY", "").strip()
    if len(seed_hex) != 64:
        sys.exit("UPDATE_SIGNING_KEY must be a 64-char hex Ed25519 seed")
    from nacl.signing import SigningKey
    sk = SigningKey(bytes.fromhex(seed_hex))
    sig = sk.sign(payload).signature
    envelope = {
        "v": 1,
        "payload": base64.b64encode(payload).decode("ascii"),
        "sig": sig.hex(),
    }
    os.makedirs(os.path.dirname(os.path.abspath(args.out)) or ".", exist_ok=True)
    with io.open(args.out, "w", encoding="utf-8", newline="\n") as f:
        json.dump(envelope, f, separators=(",", ":"), ensure_ascii=False)
    print("update manifest written:", args.out, "| version", args.version, "| setup", manifest["assets"]["setup"]["size"], "bytes, sha256", manifest["assets"]["setup"]["sha256"][:16])

if __name__ == "__main__":
    main()
