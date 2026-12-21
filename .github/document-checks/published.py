from html.parser import HTMLParser
from pathlib import Path
from hashlib import sha256

class Words(HTMLParser):
    def __init__(self, source):
        super().__init__()
        self.tags = set()
        self.parts = []
        self.feed(source)
    def handle_starttag(self, tag, attrs):
        if tag in {"script", "style"}:
            self.tags.add(tag)
    def handle_data(self, text):
        if not self.tags:
            self.parts.append(text)
    def handle_endtag(self, tag):
        self.tags.discard(tag)


# The checked-in routes include the component gallery. It is absent on the live site.
import json
import os
import re
import subprocess as sp
git=lambda *a: sp.check_output(["git", *a])
pin,tree,arm=[os.environ[k] for k in ("PRODUCT","TREE","EDITION")]
assert arm in ("main", "review")
assert git("log","-1","--format=%H %T").decode().split()==[pin,tree]
p=Path("docs/site/app.contract")
old=git("show",pin+":"+str(p))
dev=b'  components "/dev-components" render=build\n'
assert old.count(dev)==1 and old.replace(dev,b"")==p.read_bytes()
assert git("diff","--name-only","HEAD").decode().splitlines()==[str(p)]
root=Path("docs/site/dist.pages/docs")
checks=[
    ("reference/app-json/hosts-and-release","regularWhenOpen","Text files and minimized windows count."),
    ("reference/app-json/hosts-and-release","540 × 560","A standard title bar takes additional space above it."),
    ("platforms/macos","host.macos.window.named"),
]
tickets=[]
for route,*terms in checks:
    for fmt in (".html",".md"):
        raw=(root/(route+fmt)).read_bytes()
        source=raw.decode()
        words="".join(Words(source).parts) if fmt==".html" else source
        page=re.sub(r"\s+"," ",words)
        found={term:page.find(term) for term in terms}
        assert all((i>=0)==(arm=="review" or t in ["A standard title bar takes additional space above it."]) for t,i in found.items()), found
        tickets.append({"page":route+fmt, "sha256":sha256(raw).hexdigest(),
                        "found":{t:(page[max(0,i-45):i+len(t)+45] if i>=0 else None) for t,i in found.items()}})
result={"product":pin,"tree":tree,"recipe":os.environ["GITHUB_SHA"],"edition":arm,
        "routes_sha256":sha256(p.read_bytes()).hexdigest(),"pages":tickets}
with open(Path(os.environ["RUNNER_TEMP"],"readers-copy.json"),"x") as f:json.dump(result,f,indent=2)
