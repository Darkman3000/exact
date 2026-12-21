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
    try:
        v.gesture(id, "open", app)
        args = []
        if arm != "exact":
            assert track is not None, "need the sample's actual frame"
            args = ["-screen", "edge" if nested else "pages", "-trackTop", str(track[0]/3)]
            if arm == "decisions": args += ["-decisions", "YES"]
        v.launch(id, name, *args)
        v.gesture(id, "snapshot")
        measured = on_page_zero(id, 700 if nested else 500)
        bottom = measured[1] // 3
        x, y, dx, dy = {"advance": (345, 453, -240, 0),
                        "reported": (345, 453, -110, 0), "bottom": (345, bottom-24, -110, 0),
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
    v.begin("first-launch")
    app = v.install(id, "sample")
    try:
        v.gesture(id, "open", app, required=False)
        v.shot(id, "first-launch")
        v.gesture(id, "snapshot", required=False)
    finally:
        v.gesture(id, "close", required=False)
    track = None
    visits = 0
    for turn, place in enumerate(["reported"] * 4 + ["advance"] * 2):
        arms = ["ordinary", "exact"] if turn % 2 else ["exact", "ordinary"]
        if turn in (1, 3): arms.append("decisions")
        for arm in arms:
            try:
                measured = run_one(id, "sample", arm, place, turn, track)
                if track is None:
                    assert arm == "exact"
                    track = measured
                assert track == measured, (arm, turn, track, measured)
                visits += 1
            except Exception:
                v.log("failed", reason=traceback.format_exc())
    if visits != 14: raise RuntimeError(f"{visits}/14 visits finished")

if __name__ == "__main__":
    v.use_gesture_tool()
    with v.phone("26.5") as id: main(id)
