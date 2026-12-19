import argparse, re

def slugify(text, max_length=None):
    s = re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")
    if max_length is not None:
        s = s[:max_length].rstrip("-")
    return s

def main(argv=None):
    p = argparse.ArgumentParser()
    p.add_argument("text")
    p.add_argument("--max-length", type=int)
    a = p.parse_args(argv)
    print(slugify(a.text, a.max_length))

if __name__ == "__main__":
    main()
