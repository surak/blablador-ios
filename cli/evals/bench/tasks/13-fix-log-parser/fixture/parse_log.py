import re, sys
from collections import Counter

LINE = re.compile(r'"(GET|POST) \S+ HTTP/1\.1" (\d{3})')

def counts(lines):
    c = Counter()
    for line in lines:
        m = LINE.search(line)
        if m:
            c[m.group(2)] += 1
    return c

if __name__ == "__main__":
    for status, n in sorted(counts(open(sys.argv[1])).items()):
        print(status, n)
