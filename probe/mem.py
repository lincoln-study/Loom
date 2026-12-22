"""Measures where the memory of LoomLayoutBench is.

mem.py watch  BACKEND SCENE SECONDS   samples footprint while the bench repeats a scene
mem.py owners BACKEND SCENE SECONDS   malloc stacks of the moment with the most live memory
mem.py numbers BACKEND SCENE,SCENE RUNS [TAG]   peak of every run, as the arena reads it
"""
import collections, json, os, re, statistics, subprocess, sys, time

BIN = os.environ.get("PROBE_BIN", "out/bin/LoomLayoutBench")
BUNDLE = os.environ.get("LOOM_GPUI_BUNDLE", os.path.abspath("out/LoomGPUI.bundle"))
KEEP = os.environ.get("PROBE_OUT", "probe")
UNITS = {"B": 1 / 1048576, "KB": 1 / 1024, "MB": 1.0, "GB": 1024.0, "K": 1 / 1024, "M": 1.0, "G": 1024.0}


def text(*command, timeout=240):
    try:
        done = subprocess.run(command, capture_output=True, text=True, errors="replace", timeout=timeout)
        return done.stdout + (done.stderr if done.returncode else "")
    except subprocess.TimeoutExpired:
        return "timeout"


def start(backend, scene, seconds, **more):
    env = dict(os.environ, LOOM_BACKEND=backend, LOOM_GPUI_BUNDLE=BUNDLE, LOOM_GPUI_STATS="1", **more)
    log = open(f"{KEEP}/{backend}-{scene}{more.get('PROBE_TAG', '')}.log", "w")
    return subprocess.Popen([BIN, "--child", "--backend", backend, "--scenario", scene, "--loop", str(seconds)], env=env, stdout=log, stderr=log)


def footprint(pid):
    out = text("sudo", "footprint", str(pid), timeout=60)
    total = re.search(r"Footprint: ([\d.]+) (B|KB|MB|GB)", out)
    rows = {}
    for line in out.splitlines():
        found = re.match(r"\s*([\d.]+) (B|KB|MB|GB)\s+([\d.]+) (B|KB|MB|GB)\s+([\d.]+) (B|KB|MB|GB)\s+(\d+)\s+(\S.*)$", line)
        if found and found.group(8) != "TOTAL":
            rows[found.group(8).strip()] = (float(found.group(1)) * UNITS[found.group(2)], int(found.group(7)))
    return (float(total.group(1)) * UNITS[total.group(2)] if total else 0.0), rows, out


def heap(pid):
    rows = {}
    for line in text("sudo", "heap", str(pid)).splitlines():
        found = re.match(r"\s*(\d+)\s+(\d+)\s+([\d.]+)\s+(\S.*)$", line)
        if found:
            name = re.sub(r"\s{2,}", " | ", found.group(4).strip())
            count, size = rows.get(name, (0, 0))
            rows[name] = (count + int(found.group(1)), size + int(found.group(2)))
    return rows


def regions(pid):
    sizes = collections.Counter()
    dirty = collections.Counter()
    for line in text("sudo", "vmmap", str(pid)).splitlines():
        found = re.match(r"(\S.*?)\s+[0-9a-f]+-[0-9a-f]+\s+\[\s*([\d.]+)([KMG])\s+([\d.]+)([KMG])\s+([\d.]+)([KMG])\s+([\d.]+)([KMG])\]", line)
        if found:
            key = (found.group(1).strip(), found.group(2) + found.group(3))
            sizes[key] += 1
            dirty[key] += (float(found.group(6)) * UNITS[found.group(7)]) + (float(found.group(8)) * UNITS[found.group(9)])
    return sizes, dirty


def table(title, rows, least=0.7):
    shown = sorted(((v[0], v[1], k) for k, v in rows.items() if v[0] >= least), reverse=True)
    print(title + " | " + ", ".join(f"{k} {mb:.1f} ({n})" for mb, n, k in shown))


def watch(backend, scene, seconds):
    process = start(backend, scene, seconds)
    begun = time.time()
    samples, first = [], None
    while process.poll() is None and time.time() - begun < seconds - 6:
        at = time.time() - begun
        total, rows, out = footprint(process.pid)
        if total:
            samples.append((at, total, rows, out))
        if first is None and at > 9:
            first = (at, heap(process.pid))
        time.sleep(0.15)
    print(f"\n=== {backend} {scene}: {len(samples)} samples in {seconds} s")
    if not samples:
        print(open(f"{KEEP}/{backend}-{scene}.log").read()[-1500:])
        return
    for span in range(0, int(seconds), 6):
        part = [s[1] for s in samples if span <= s[0] < span + 6]
        if part:
            print(f"  {span:3d}-{span + 6:3d} s: lowest {min(part):.0f} highest {max(part):.0f} MB")
    high = max(samples[len(samples) // 4:], key=lambda s: s[1])
    table(f"HIGH {backend} {scene} at {high[0]:.0f} s {high[1]:.0f} MB", high[2])
    third = max(1, len(samples) // 3)
    early, late = min(samples[third // 2:third + 1], key=lambda s: s[1]), min(samples[-third:], key=lambda s: s[1])
    table(f"LOW early at {early[0]:.0f} s {early[1]:.0f} MB", early[2])
    table(f"LOW late at {late[0]:.0f} s {late[1]:.0f} MB", late[2])
    grown = {k: (late[2][k][0] - early[2].get(k, (0, 0))[0], late[2][k][1] - early[2].get(k, (0, 0))[1]) for k in late[2]}
    table(f"GROWN between them", {k: v for k, v in grown.items() if v[0] > 0}, 0.2)
    open(f"{KEEP}/{backend}-{scene}-footprint.txt", "w").write(high[3])
    if process.poll() is None:
        if first:
            last = heap(process.pid)
            more = sorted(((v[1] - first[1].get(k, (0, 0))[1], v[0] - first[1].get(k, (0, 0))[0], k) for k, v in last.items()), reverse=True)
            print("  heap growth by bytes: " + "; ".join(f"{k} +{n} +{b // 1024} KB" for b, n, k in more[:22] if b > 0))
            print("  heap growth by count: " + "; ".join(f"{k} +{n}" for b, n, k in sorted(more, key=lambda r: -r[1])[:22] if n > 0))
            print("  heap largest: " + "; ".join(f"{k} {v[0]} x {v[1] / 1048576:.1f} MB" for k, v in sorted(last.items(), key=lambda i: -i[1][1])[:18]))
        best = None
        for _ in range(6):
            if process.poll() is not None:
                break
            sizes, dirty = regions(process.pid)
            if sum(dirty.values()) > (sum(best[1].values()) if best else 0):
                best = (sizes, dirty)
        if best:
            print("  regions: " + "; ".join(f"{k[0]} {k[1]} x{best[0][k]} = {mb:.1f}" for k, mb in best[1].most_common(34) if mb >= 0.8))
        summary = text("sudo", "vmmap", "--summary", str(process.pid))
        tail = summary[summary.find("MALLOC ZONE"):] if "MALLOC ZONE" in summary else ""
        print("\n".join("  " + line[:170] for line in tail.splitlines()[:10]))
    process.wait()
    log = open(f"{KEEP}/{backend}-{scene}.log").read()
    lines = [line.split("| MB:")[1].strip() for line in log.splitlines() if "| MB:" in line]
    if lines:
        print("  renderer MB: " + " / ".join(lines[-4:]))
    others = [line for line in log.splitlines() if "Loom GPUI ms per frame" in line]
    if others:
        print("  " + others[-1][-900:])


NOISE = re.compile(r"^(malloc|calloc|realloc|_malloc|malloc_type|swift_slowAlloc|swift_alloc|swift::swift_slowAlloc|_swift_allocObject_|operator new|__rust|alloc::|<alloc::|core::|_os_|CFAllocator|_CFRuntime|__CFAlloc)")


def owners(backend, scene, seconds):
    process = start(backend, scene, seconds, MallocStackLogging="1", PROBE_TAG="-owners")
    time.sleep(max(10, seconds - 25))
    out = text("sudo", "malloc_history", str(process.pid), "-highWaterMark", "-allBySize", timeout=420)
    open(f"{KEEP}/{backend}-{scene}-owners.txt", "w").write(out)
    process.kill()
    process.wait()
    groups = collections.defaultdict(lambda: [0, 0])
    total = 0
    for line in out.splitlines():
        found = re.match(r"\s*(\d+) calls? for (\d+) bytes: (.*)$", line)
        if not found:
            continue
        frames = [re.sub(r"\s+0x[0-9a-f]+|\(in [^)]*\)|\[[^\]]*\]|\s\+\s\d+", "", f).strip() for f in found.group(3).split(" | ")]
        frames = [f for f in frames if f]
        while len(frames) > 1 and NOISE.match(frames[-1]):
            frames.pop()
        key = " < ".join(f[:78] for f in reversed(frames[-9:]))
        groups[key][0] += int(found.group(1))
        groups[key][1] += int(found.group(2))
        total += int(found.group(2))
    print(f"\n=== owners {backend} {scene}: {total / 1048576:.1f} MB live at the peak, {len(groups)} stacks")
    if not groups:
        print(out[:1500])
    for key, (count, size) in sorted(groups.items(), key=lambda g: -g[1][1])[:28]:
        print(f"  {size / 1048576:6.2f} MB {count:6d} x  {key}")


def numbers(backend, scenes, runs):
    tag = sys.argv[5] if len(sys.argv) > 5 else "base"
    out = f"{KEEP}/numbers-{backend}-{tag}.json"
    env = dict(os.environ, LOOM_BACKEND=backend, LOOM_GPUI_BUNDLE=BUNDLE)
    done = subprocess.run([BIN, "--backend", backend, "--scenario", scenes, "--runs", str(runs), "--json", out], env=env, capture_output=True, text=True)
    if not os.path.exists(out):
        print("FAILED", backend, tag, (done.stdout + done.stderr)[-1200:])
        return
    for name, scenario in json.load(open(out))["scenarios"].items():
        each = scenario["perRun"]
        middle = lambda key: statistics.median(r[key] for r in each)
        peaks = [r["peakMegabytes"] for r in each]
        slope = statistics.median(b - a for a, b in zip(peaks, peaks[1:])) if len(peaks) > 1 else 0
        print(f"NUM {backend} {tag:14s} {name:22s} peak {middle('peakMegabytes'):6.1f} steady {middle('steadyMegabytes'):6.1f} per run {[round(p) for p in peaks]} growth {slope:+.1f} | frame {middle('frameMs'):.2f} ms gpu {middle('gpuMs'):.2f} instr {middle('megaInstructions'):.2f} M dropped {scenario.get('droppedFrames')}")


def pair(first_second, scenes, rounds):
    """Alternates two builds (directories with bin/ and LoomGPUI.bundle) on every scene, one run each time."""
    folders = first_second.split(",")
    rows = []
    for scene in scenes.split(","):
        found = {folder: [] for folder in folders}
        for turn in range(rounds):
            for folder in folders if turn % 2 == 0 else folders[::-1]:
                out = f"{KEEP}/pair.json"
                if os.path.exists(out):
                    os.remove(out)
                env = dict(os.environ, LOOM_BACKEND="gpui", LOOM_GPUI_BUNDLE=os.path.abspath(f"{folder}/LoomGPUI.bundle"))
                done = subprocess.run([f"{folder}/bin/LoomLayoutBench", "--backend", "gpui", "--scenario", scene, "--runs", "1", "--json", out],
                                      env=env, capture_output=True, text=True, errors="replace")
                if not os.path.exists(out):
                    print("FAILED", folder, scene, (done.stdout + done.stderr)[-700:])
                    continue
                refused = [line for line in (done.stdout + done.stderr).splitlines() if "refused" in line or "Loom GPUI v2" in line]
                if refused:
                    print("REFUSED", folder, scene, len(refused), refused[0][:300])
                for scenario in json.load(open(out))["scenarios"].values():
                    found[folder] += scenario["perRun"]
        old, new = (found[f] for f in folders)
        if not old or not new:
            continue
        middle = lambda runs, key: statistics.median(r[key] for r in runs)
        cells = []
        for key, unit in [("peakMegabytes", "MB"), ("steadyMegabytes", "MB"), ("frameMs", "ms")]:
            a, b = middle(old, key), middle(new, key)
            cells.append(f"{key} {a:.2f} -> {b:.2f} {unit} ({(b / a - 1) * 100 if a else 0:+.1f} %)")
        rows.append((scene, middle(old, "peakMegabytes"), middle(new, "peakMegabytes")))
        print(f"PAIR {scene:22s} " + " | ".join(cells) + f" | peaks {[round(r['peakMegabytes']) for r in old]} {[round(r['peakMegabytes']) for r in new]}")
        sys.stdout.flush()
    print("PAIR total", len(rows), "scenes,", sum(1 for _, a, b in rows if b < a * 0.97), "lower by 3 % or more,", sum(1 for _, a, b in rows if b < a * 0.85), "by 15 % or more,", sum(1 for _, a, b in rows if b > a * 1.03), "higher by 3 % or more")


os.makedirs(KEEP, exist_ok=True)
{"watch": watch, "owners": owners, "numbers": numbers, "pair": pair}[sys.argv[1]](sys.argv[2], sys.argv[3], int(sys.argv[4]))
sys.stdout.flush()
