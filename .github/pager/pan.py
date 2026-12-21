"""Compare the snap with a paging UIScrollView on the same phone."""
import json, shutil, time, traceback
import visit as v

def bands(id, name):
    image = v.shot(id, name)
    r = json.loads(v.run(v.home/"bands", image))
    assert r["size"][0] == 1206, r
    return r

def on_page_zero(id, expected):
    end = time.monotonic() + 30
    previous = None
    i = 0
    while True:
        r = bands(id, "ready-" + str(i))
        if r["blue"] and not r["orange"]:
            top, bottom = r["blue"][0][0], r["blue"][-1][1]
            if bottom - top > 1.5 * expected and previous == [top, bottom]:
                return previous
            previous = [top, bottom]
        if time.monotonic() > end: raise AssertionError(r)
        i += 1
        time.sleep(1)

def run_one(id, page, arm, place, turn, track):
    name = page if arm == "exact" else "ordinary"
    nested = page == "at-the-edge"
    v.begin(f"{page}-{arm}-{place}-{turn}")
    app = v.install(id, name)
    v.gesture(id, "open", app)
    try:
        args = []
        if arm != "exact":
            assert track is not None, "need the sample's actual frame"
            args = ["-screen", "edge" if nested else "pages", "-trackTop", str(track[0]/3)]
            if arm == "decisions": args += ["-decisions", "YES"]
        v.launch(id, name, *args)
        v.gesture(id, "snapshot")
        measured = on_page_zero(id, 700 if nested else 500)
        bottom = measured[1] // 3
        x, y, dx, dy = {"reported": (345, 453, -110, 0), "bottom": (345, bottom-24, -110, 0),
                        "list": (205, bottom-140, 0, -225)}[place]
        v.log("pan", page=page, arm=arm, where=place, track=measured, start=[x,y], delta=[dx,dy])
        with v.film(id, "flick"):
            time.sleep(1)
            v.gesture(id, "gesture", "pan", str(x), str(y), str(dx), str(dy), "300")
            time.sleep(3)
        after = bands(id, "rest")
        v.log("page-at-rest", **after)
        v.gesture(id, "snapshot")
        if arm != "exact":
            container = v.Path(v.sim("get_app_container", id, app, "data"))
            shutil.copyfile(container/"Documents/events.jsonl", v.case/"app.jsonl")
        return measured
    finally:
        v.gesture(id, "close", required=False)

def main(id):
    tracks = {}
    failed = False
    for page in ("sample", "at-the-edge"):
        rounds = [("reported", ["exact", "ordinary"]), ("reported", ["ordinary","exact","decisions"])]
        if page == "at-the-edge":
            rounds += [("bottom", ["ordinary", "exact"]), ("list", ["exact", "ordinary"])]
        for turn, (place, arms) in enumerate(rounds):
            for arm in arms:
                if arm != "exact" and page not in tracks: continue
                try:
                    position = run_one(id, page, arm, place, turn, tracks.get(page))
                    if arm == "exact": tracks[page] = position
                except Exception:
                    failed = True
                    v.log("failed", reason=traceback.format_exc())
        if page not in tracks: failed = True
    if failed: raise RuntimeError("Some visits were incomplete. See their event logs.")

if __name__ == "__main__":
    v.use_gesture_tool()
    with v.phone("26.5") as id: main(id)
