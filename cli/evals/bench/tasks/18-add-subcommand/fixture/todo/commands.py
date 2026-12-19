from todo import store

def add(args):
    items = store.load()
    items.append({"text": " ".join(args.text), "done": False})
    store.save(items)

def list_(args):
    for i, it in enumerate(store.load(), 1):
        print(f"{i}. [{'x' if it['done'] else ' '}] {it['text']}")

COMMANDS = {"add": add, "list": list_}
