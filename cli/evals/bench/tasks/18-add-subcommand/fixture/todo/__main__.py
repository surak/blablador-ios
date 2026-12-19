import argparse
from todo.commands import COMMANDS

p = argparse.ArgumentParser(prog="todo")
sub = p.add_subparsers(dest="cmd", required=True)
a = sub.add_parser("add"); a.add_argument("text", nargs="+")
sub.add_parser("list")
args = p.parse_args()
COMMANDS[args.cmd](args)
