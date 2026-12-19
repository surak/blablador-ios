import argparse, re

def slugify(text):
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")

def main(argv=None):
    p = argparse.ArgumentParser()
    p.add_argument("text")
    a = p.parse_args(argv)
    print(slugify(a.text))

if __name__ == "__main__":
    main()
