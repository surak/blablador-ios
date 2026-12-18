#!/usr/bin/env python3
"""Puts the libraries the apps' previews use into shared/web, from npm packages of the versions below.

    scripts/web-assets.py            write the files
    scripts/web-assets.py --verify   check that the files in shared/web are exactly what this would write (CI runs it)

Each package is checked against the SHA-512 npm lists for it, recorded here. To update one, change its version, run
this, and put the hash it prints in place of the old one after checking it against npm. Nothing in a package is run.
"""
import base64, hashlib, io, pathlib, re, sys, tarfile, urllib.request

PACKAGES = {
    "katex": ("0.16.47", "Eeo8Ys1doU1z+x8AZsPpQu+p/QcZBI5PeOo7QGQdy2x2m0MU/hYagBbGOmXwr5KVbEfVuWv9LpnQWeehogurjg=="),
    "marked": ("12.0.2", "qXUm7e/YKFoqFPYPa3Ukg9xlI5cyAtGmyEIzMfW//m6kXwCy2Ps9DYf5ioijFKQ8qyuscrHoY04iJGctu2Kg0Q=="),
    "mermaid": ("11.17.2", "V6K3C8EBdEsPFZXSKMJe6ppQOENxuHARr9GvHX4hh47lAbhMRD9qf4oEK7LoaRQxULMa80/qt5gHO73aCleBBg=="),
    "dompurify": ("3.5.1", "9fRTM0QJhaSDzR2y4Ym59AW3J3wvNIsQrFQmDilCsExEA/Daks2t5UXh75tE38PB7v8S2/3+JP1UT89Zo9YvEg=="),
}
OUT = pathlib.Path(__file__).resolve().parent.parent / "shared" / "web"
VERIFY = sys.argv[1:] == ["--verify"]
differ = []


def package(name):
    version, expected = PACKAGES[name]
    with urllib.request.urlopen(f"https://registry.npmjs.org/{name}/-/{name}-{version}.tgz") as response:
        data = response.read()
    found = base64.b64encode(hashlib.sha512(data).digest()).decode()
    if found != expected:
        raise SystemExit(f"{name} {version}: the package's SHA-512 is {found}, not the one recorded here")
    archive = tarfile.open(fileobj=io.BytesIO(data))
    return lambda path: archive.extractfile(f"package/{path}").read()


def write(name, data):
    data = re.sub(rb"\n?//# sourceMappingURL=\S+\s*$", b"\n", data)
    # They are placed inside the page, where this would end the script.
    if b"</script" in data.lower():
        raise SystemExit(f"{name} contains </script")
    if VERIFY:
        if not (OUT / name).is_file() or (OUT / name).read_bytes() != data:
            differ.append(name)
    else:
        (OUT / name).write_bytes(data)


katex, marked, mermaid, purify = (package(n) for n in ("katex", "marked", "mermaid", "dompurify"))
write("katex.min.js", katex("dist/katex.min.js"))
write("auto-render.min.js", katex("dist/contrib/auto-render.min.js"))
write("marked.min.js", marked("marked.min.js"))
write("mermaid.min.js", mermaid("dist/mermaid.min.js"))
write("purify.min.js", purify("dist/purify.min.js"))


# The fonts go into the style sheet, so the page needs no other file.
def font(match):
    data = base64.b64encode(katex(f"dist/fonts/{match[1]}.woff2")).decode()
    return f'src:url(data:font/woff2;base64,{data}) format("woff2")'


css = re.sub(r'src:url\(fonts/([\w-]+)\.woff2\) format\("woff2"\)[^;}]*', font, katex("dist/katex.min.css").decode())
assert "url(fonts/" not in css
write("katex.min.css", css.encode())
licences = [("KaTeX", katex("LICENSE")), ("marked", marked("LICENSE.md")), ("Mermaid", mermaid("LICENSE")), ("DOMPurify", purify("LICENSE"))]
write("LICENSES.txt", ("\n\n".join(f"===== {name} =====\n\n{text.decode().strip()}" for name, text in licences) + "\n").encode())
if differ:
    raise SystemExit("not as npm publishes them: " + ", ".join(differ) + " (run scripts/web-assets.py)")
if VERIFY:
    print("shared/web: the libraries are as npm publishes them")
