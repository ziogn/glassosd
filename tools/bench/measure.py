#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 notihub contributors
# SPDX-License-Identifier: GPL-2.0-or-later
"""Measure notiHub / glassosd against the PRD 7.4 performance protocol.

Runs every measurement in a throwaway session: a private minimal
dbus-daemon, a private HOME / XDG_* tree, and the existing Wayland display.
The host session bus is never touched.  Login-time page cache cannot be
dropped without root; the report records that fact.

This script deliberately uses python3-dbus (already required by the
reference machine).  It is a benchmark tool, not a runtime dependency.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import dbus

ROOT = Path(__file__).resolve().parents[2]
TRACER_SRC = Path(__file__).resolve().parent / "wayland_trace.c"
TRACER_SO = ROOT / "build" / "bench" / "wayland_trace.so"
CLOCK_SRC = Path(__file__).resolve().parent / "wayland_clock.c"
CLOCK_BIN = ROOT / "build" / "bench" / "wayland_clock"
NOTIFY_NAME = "org.freedesktop.Notifications"
NOTIFY_PATH = "/org/freedesktop/Notifications"
NOTIFY_IFACE = "org.freedesktop.Notifications"

ISOLATION_CONFIG = """[Notifications]
Enabled=true
Limit=100
CoalesceThreshold=0
CoalesceWindowMs=0
AutoCollapseOver=1000
IdleThresholdMs=0
HoverPause=false
"""


def ensure_tracer():
    if not TRACER_SO.exists() or TRACER_SO.stat().st_mtime < TRACER_SRC.stat().st_mtime:
        TRACER_SO.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            ["cc", "-shared", "-fPIC", "-O2", "-o", str(TRACER_SO), str(TRACER_SRC), "-ldl"],
            check=True,
        )


def ensure_clock_helper():
    if not CLOCK_BIN.exists() or CLOCK_BIN.stat().st_mtime < CLOCK_SRC.stat().st_mtime:
        CLOCK_BIN.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            ["cc", "-O2", "-o", str(CLOCK_BIN), str(CLOCK_SRC), "-lwayland-client"],
            check=True,
        )


class Target:
    def __init__(self, binary: Path, config_name: str | None = None,
                 data_dir: str | None = None, control_bus: str | None = None,
                 control_iface: str | None = None, trace_kind: str | None = None):
        self.binary = binary.resolve()
        name = self.binary.name
        self.config_name = config_name or ("notihubrc" if name == "notihub" else "glassosdrc")
        self.data_dir = data_dir or ("notihub" if name == "notihub" else "glassosd")
        self.control_bus = control_bus or ("org.notihub.Daemon" if name == "notihub" else "org.glassosd.Daemon")
        self.control_iface = control_iface or ("org.notihub.Control" if name == "notihub" else "org.glassosd.Control")
        # The Rust UI reaches Wayland through dlopened libwayland-client, which
        # binds internal protocol marshal calls locally, so the LD_PRELOAD hook
        # of wl_proxy_marshal_flags used for the Qt baseline never fires.  For
        # it, use libwayland's own client-side WAYLAND_DEBUG timestamps and
        # calibrate them against CLOCK_MONOTONIC (see wayland_clock.c).
        self.trace_kind = trace_kind or ("wayland-debug" if name == "notihub" else "preload")


class IsolatedSession:
    """One daemon under one private bus and one private XDG tree."""

    def __init__(self, target: Target, config: str | None = None, trace: bool = False,
                 auto_spawn: bool = True):
        self.target = target
        self.config = config
        self.trace = trace
        self.root: Path | None = None
        self.bus_pid: int | None = None
        self.bus_addr: str | None = None
        self.proc: subprocess.Popen | None = None
        self.log = None
        self.conn = None
        self.trace_path: Path | None = None
        self.launch_time = 0.0
        self.auto_spawn = auto_spawn

    def __enter__(self):
        self.root = Path(tempfile.mkdtemp(prefix="nh-bench-"))
        for d in ("home", "config", "data", "cache", "configdirs"):
            (self.root / d).mkdir()
        bus_conf = self.root / "bus.conf"
        bus_xml = "\n".join([
            '<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"',
            ' "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">',
            "<busconfig>",
            "  <type>session</type>",
            f"  <listen>unix:path={self.root / 'bus'}</listen>",
            "  <auth>EXTERNAL</auth>",
            '  <policy context="default">',
            '    <allow send_destination="*" eavesdrop="true"/>',
            '    <allow eavesdrop="true"/>',
            '    <allow own="*"/>',
            "  </policy>",
            "</busconfig>",
            "",
        ])
        bus_conf.write_text(bus_xml)
        out = subprocess.check_output(
            ["dbus-daemon", f"--config-file={bus_conf}", "--fork", "--print-address=1", "--print-pid=1"],
            text=True,
        ).splitlines()
        if len(out) < 2:
            raise RuntimeError(f"unexpected dbus-daemon output: {out!r}")
        self.bus_addr = out[0].strip()
        self.bus_pid = int(out[1].strip())
        if self.config is not None:
            (self.root / "config" / self.target.config_name).write_text(self.config)
        if self.trace:
            self.trace_path = self.root / "trace.log"
        env = os.environ.copy()
        env.update({
            "DBUS_SESSION_BUS_ADDRESS": self.bus_addr,
            "HOME": str(self.root / "home"),
            "XDG_CONFIG_HOME": str(self.root / "config"),
            "XDG_CONFIG_DIRS": str(self.root / "configdirs"),
            "XDG_DATA_HOME": str(self.root / "data"),
            "XDG_CACHE_HOME": str(self.root / "cache"),
        })
        if self.trace:
            if self.target.trace_kind == "preload":
                ensure_tracer()
                env["LD_PRELOAD"] = str(TRACER_SO)
                env["WL_TRACE_LOG"] = str(self.trace_path)
            else:
                env["WAYLAND_DEBUG"] = "1"
        self.env = env
        self.log = open(self.root / "daemon.log", "wb")
        if self.auto_spawn:
            self.spawn()
        return self

    def spawn(self):
        if self.proc is not None:
            raise RuntimeError("daemon already spawned")
        self.launch_time = time.monotonic()
        self.proc = subprocess.Popen(
            [str(self.target.binary)], env=self.env,
            stdout=self.log, stderr=subprocess.STDOUT,
            start_new_session=True,
        )

    def connect(self):
        if self.conn is None:
            self.conn = dbus.bus.BusConnection(self.bus_addr)
        return self.conn

    def wait_ready(self, timeout: float = 15.0, conn=None):
        conn = conn or self.connect()
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self.proc.poll() is not None:
                raise RuntimeError(
                    f"daemon exited with {self.proc.returncode}: "
                    + self.log_text()[-2000:]
                )
            try:
                if conn.name_has_owner(NOTIFY_NAME):
                    obj = conn.get_object(NOTIFY_NAME, NOTIFY_PATH)
                    iface = dbus.Interface(obj, NOTIFY_IFACE)
                    info = iface.GetServerInformation(timeout=0.5)
                    return time.monotonic(), [str(x) for x in info]
            except dbus.DBusException:
                pass
            time.sleep(0.002)
        raise RuntimeError("daemon did not answer GetServerInformation in time: " + self.log_text()[-2000:])

    def notify_interface(self):
        conn = self.connect()
        return dbus.Interface(conn.get_object(NOTIFY_NAME, NOTIFY_PATH), NOTIFY_IFACE)

    def control_interface(self):
        conn = self.connect()
        return dbus.Interface(
            conn.get_object(self.target.control_bus, "/Control"),
            self.target.control_iface,
        )

    def history_path(self) -> Path:
        return self.root / "data" / self.target.data_dir / "history.json"

    def log_text(self) -> str:
        try:
            return (self.root / "daemon.log").read_bytes().decode("utf-8", "replace")
        except OSError:
            return ""

    def __exit__(self, *exc):
        if self.conn is not None:
            try:
                self.conn.close()
            except Exception:
                pass
        if self.proc is not None:
            try:
                os.killpg(self.proc.pid, signal.SIGTERM)
                self.proc.wait(timeout=5)
            except Exception:
                try:
                    os.killpg(self.proc.pid, signal.SIGKILL)
                except Exception:
                    pass
                try:
                    self.proc.wait(timeout=2)
                except Exception:
                    pass
        if self.log is not None:
            self.log.close()
        if self.bus_pid:
            try:
                os.kill(self.bus_pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
        if self.root is not None:
            shutil.rmtree(self.root, ignore_errors=True)


def notify_call(iface, app: str, summary: str, body: str, *, tag: str | None = None,
                expire: int = 5000, urgency: str | None = None, app_icon: str = ""):
    arr = dbus.Array([], signature="s")
    hints = dbus.Dictionary({}, signature="sv")
    if tag is not None:
        hints["x-dunst-stack-tag"] = dbus.String(tag)
    if urgency is not None:
        hints["urgency"] = dbus.Byte({"low": 0, "normal": 1, "critical": 2}[urgency])
    return iface.Notify(app, dbus.UInt32(0), app_icon, summary, body, arr, hints, dbus.Int32(expire))


def parse_trace(path: Path, offset: int = 0):
    events = []
    if not path.exists():
        return events
    with open(path, "rb") as f:
        f.seek(offset)
        data = f.read().decode("utf-8", "replace")
    for line in data.splitlines():
        parts = line.split()
        if len(parts) == 3 and parts[0] in ("A", "C"):
            try:
                events.append((float(parts[1]), parts[0], parts[2]))
            except ValueError:
                pass
    return events


def calibrate_wayland_clock():
    """Offset such that (WAYLAND_DEBUG_ts / 1000) - offset == CLOCK_MONOTONIC."""
    ensure_clock_helper()
    env = os.environ.copy()
    env["WAYLAND_DEBUG"] = "1"
    proc = subprocess.run(
        [str(CLOCK_BIN)], env=env, stderr=subprocess.PIPE, stdout=subprocess.PIPE,
        text=True, timeout=10, check=False,
    )
    match = re.search(r"^\[\s*([0-9.]+)\]\s+.*-> wl_display#1\.sync", proc.stderr, re.M)
    if proc.returncode != 0 or match is None:
        raise RuntimeError(f"wayland clock calibration failed: {proc.stderr[-500:]}")
    mono = float(proc.stdout.strip())
    return float(match.group(1)) / 1000.0 - mono


def parse_wayland_debug(path: Path, offset: int, clock_offset: float):
    """Parse notihub.log WAYLAND_DEBUG client sends into (mono, kind, surface)."""
    events = []
    if not path.exists():
        return events
    with open(path, "rb") as f:
        f.seek(offset)
        data = f.read().decode("utf-8", "replace")
    pattern = re.compile(r"^\[\s*([0-9.]+)\]\s+->\s+wl_surface#(\d+)\.(attach|commit)\(")
    for line in data.splitlines():
        match = pattern.search(line)
        if match is None:
            continue
        ts = float(match.group(1)) / 1000.0 - clock_offset
        kind = "A" if match.group(3) == "attach" else "C"
        events.append((ts, kind, "wl_surface#" + match.group(2)))
    return events


def summarize_values(values):
    if not values:
        return None
    ordered = sorted(values)
    def pct(p):
        if len(ordered) == 1:
            return ordered[0]
        idx = (len(ordered) - 1) * p
        lo = int(idx)
        hi = min(lo + 1, len(ordered) - 1)
        return ordered[lo] + (ordered[hi] - ordered[lo]) * (idx - lo)
    return {
        "n": len(values),
        "min_ms": round(ordered[0], 3),
        "median_ms": round(statistics.median(ordered), 3),
        "mean_ms": round(statistics.mean(ordered), 3),
        "p95_ms": round(pct(0.95), 3),
        "max_ms": round(ordered[-1], 3),
    }


def measure_cold_start(target: Target, runs: int, timeout: float):
    records = []
    for i in range(runs):
        # Build the private bus/XDG tree first, open the D-Bus connection
        # before timing, then spawn so connection setup is not billed to startup.
        with IsolatedSession(target, auto_spawn=False) as s:
            conn = dbus.bus.BusConnection(s.bus_addr)
            try:
                s.spawn()
            except Exception:
                conn.close()
                raise
            ready_ts, info = s.wait_ready(timeout=timeout, conn=conn)
            elapsed_ms = (ready_ts - s.launch_time) * 1000
            conn.close()
            records.append({
                "run": i + 1,
                "cold_start_ms": round(elapsed_ms, 3),
                "server_info": info,
            })
    values = [r["cold_start_ms"] for r in records]
    return {
        "target": str(target.binary),
        "method": "Popen -> GetServerInformation reply; fresh private bus and XDG tree per run; "
                  "page cache not dropped (no root)",
        "runs": records,
        "summary": summarize_values(values),
        "median_ms": round(statistics.median(values), 3),
    }


def measure_idle_rss(target: Target, runs: int, idle_seconds: float):
    records = []
    for i in range(runs):
        with IsolatedSession(target) as s:
            s.wait_ready()
            remaining = s.launch_time + idle_seconds - time.monotonic()
            if remaining > 0:
                time.sleep(remaining)
            if s.proc.poll() is not None:
                raise RuntimeError("daemon exited during idle measurement")
            status = Path(f"/proc/{s.proc.pid}/status").read_text()
            vm_rss = next(line for line in status.splitlines() if line.startswith("VmRSS:"))
            kb = int(vm_rss.split()[1])
            records.append({"run": i + 1, "rss_kb": kb, "rss_mib": round(kb / 1024, 2)})
    values = [r["rss_kb"] for r in records]
    return {
        "target": str(target.binary),
        "method": f"/proc/<pid>/status VmRSS after {idle_seconds:.0f}s idle, empty history, default config",
        "runs": records,
        "summary_kb": summarize_values(values),
        "median_kb": round(statistics.median(values), 1),
        "median_mib": round(statistics.median(values) / 1024, 2),
    }


def measure_latency(target: Target, count: int, interval: float):
    if target.trace_kind == "preload":
        ensure_tracer()
        clock_offset = 0.0
    else:
        clock_offset = calibrate_wayland_clock()
    with IsolatedSession(target, config=ISOLATION_CONFIG, trace=True) as s:
        s.wait_ready()
        time.sleep(1.5)
        iface = s.notify_interface()
        # Warm up the model, renderer and icon cache.
        for i in range(3):
            notify_call(iface, f"warmup-{i}", "warmup", "warmup", tag=f"warmup-{i}", expire=1000)
            time.sleep(0.3)
        time.sleep(1.2)
        if target.trace_kind == "preload":
            offset = s.trace_path.stat().st_size if s.trace_path.exists() else 0
        else:
            offset = os.fstat(s.log.fileno()).st_size
        records = []
        start = time.monotonic()
        for i in range(count):
            t0 = time.monotonic()
            nid = notify_call(
                iface, f"bench-app-{i}", f"bench summary {i}", "benchmark body",
                tag=f"bench-tag-{i}", expire=5000,
            )
            t1 = time.monotonic()
            records.append({
                "i": i, "id": int(nid), "t_send": t0, "t_reply": t1,
                "reply_ms": (t1 - t0) * 1000,
            })
            next_at = start + (i + 1) * interval
            now = time.monotonic()
            if next_at > now:
                time.sleep(next_at - now)
        time.sleep(0.8)
        if target.trace_kind == "preload":
            events = parse_trace(s.trace_path, offset)
        else:
            events = parse_wayland_debug(s.root / "daemon.log", offset, clock_offset)
    attaches = [e for e in events if e[1] == "A"]
    commits = [e for e in events if e[1] == "C"]
    a_times = [e[0] for e in attaches]
    c_times = [e[0] for e in commits]
    import bisect
    for r in records:
        t0, t1 = r["t_send"], r["t_reply"]
        idx = bisect.bisect_left(a_times, t0)
        aidx = bisect.bisect_left(c_times, t0)
        r["first_attach_ms"] = (a_times[idx] - t0) * 1000 if idx < len(a_times) else None
        r["first_commit_ms"] = (c_times[aidx] - t0) * 1000 if aidx < len(c_times) else None
        # Attribution that ignores frames committed while the Notify call is in flight.
        aidx2 = bisect.bisect_left(a_times, t1)
        r["first_attach_after_reply_ms"] = (a_times[aidx2] - t0) * 1000 if aidx2 < len(a_times) else None
        cidx2 = bisect.bisect_left(c_times, t1)
        r["first_commit_after_reply_ms"] = (c_times[cidx2] - t0) * 1000 if cidx2 < len(c_times) else None
        r["surface"] = attaches[idx][2] if idx < len(attaches) else None
        r["attach_events_total"] = len(attaches)
    lat_after_send = [r["first_attach_ms"] for r in records if r["first_attach_ms"] is not None]
    lat_reply_attr = [r["first_attach_after_reply_ms"] for r in records
                      if r["first_attach_after_reply_ms"] is not None]
    lat_commit_reply = [r["first_commit_after_reply_ms"] for r in records
                        if r["first_commit_after_reply_ms"] is not None]
    replies = [r["reply_ms"] for r in records]
    return {
        "target": str(target.binary),
        "method": {
            "count": count,
            "interval_ms": round(interval * 1000, 1),
            "config": ISOLATION_CONFIG.strip().splitlines(),
            "tracer": (
                "LD_PRELOAD wl_proxy_marshal_flags interposer; "
                "wl_surface attach opcode 1 / commit opcode 6; CLOCK_MONOTONIC"
                if target.trace_kind == "preload" else
                "WAYLAND_DEBUG=1 client-side libwayland timestamps for "
                "-> wl_surface#.attach / .commit; converted to CLOCK_MONOTONIC "
                "with the calibrate_wayland_clock() roundtrip helper"
            ),
            "attribution": "primary: first wl_surface attach >= Notify reply (the reply is "
                           "sent after the new notification is handed to the renderer, so the "
                           "next presented frame contains it; filters frames of earlier cards "
                           "that were still animating during the D-Bus call). Diagnostics: "
                           "first attach after send and first commit after reply.",
            "warmup": 3,
        },
        "records": records,
        "latency_ms": summarize_values(lat_reply_attr),
        "latency_first_attach_after_send_ms": summarize_values(lat_after_send),
        "latency_first_commit_after_reply_ms": summarize_values(lat_commit_reply),
        "reply_ms": summarize_values(replies),
        "p95_ms": summarize_values(lat_reply_attr)["p95_ms"] if lat_reply_attr else None,
        "trace_events": {"attach": len(attaches), "commit": len(commits)},
    }


def read_history(path: Path):
    if not path.exists():
        return None
    try:
        data = json.loads(path.read_text())
    except Exception as exc:
        return {"error": str(exc)}
    if not isinstance(data, list):
        return {"error": f"history is not a list: {type(data).__name__}"}
    return data


def send_concurrent(target: Target, bus_addr: str, items, barrier_timeout=20.0):
    barrier = threading.Barrier(len(items), timeout=barrier_timeout)
    results = [None] * len(items)
    errors = []
    def worker(idx, item):
        try:
            conn = dbus.bus.BusConnection(bus_addr)
        except Exception as exc:
            errors.append((idx, str(exc)))
            return
        try:
            iface = dbus.Interface(conn.get_object(NOTIFY_NAME, NOTIFY_PATH), NOTIFY_IFACE)
            barrier.wait()
            t0 = time.monotonic()
            nid = notify_call(iface, item["app"], item["summary"], item["body"],
                              tag=item.get("tag"), expire=item.get("expire", 6000),
                              urgency=item.get("urgency"))
            t1 = time.monotonic()
            results[idx] = {"id": int(nid), "send_ms": (t1 - t0) * 1000, "t0": t0, "t1": t1}
        except Exception as exc:
            errors.append((idx, str(exc)))
        finally:
            try:
                conn.close()
            except Exception:
                pass
    threads = [threading.Thread(target=worker, args=(i, item), daemon=True)
               for i, item in enumerate(items)]
    t_start = time.monotonic()
    for t in threads:
        t.start()
    for t in threads:
        t.join(timeout=30)
    t_end = time.monotonic()
    return results, errors, t_start, t_end


def measure_load(target: Target):
    out = {"target": str(target.binary), "method": "default config, fresh XDG tree per scenario"}
    # 1. 30 simultaneous notifications from one app -> one merged card, 30 history rows.
    with IsolatedSession(target) as s:
        s.wait_ready()
        time.sleep(1.5)
        items = [{"app": "bench-burst", "summary": f"burst {i}", "body": f"body {i}"} for i in range(30)]
        results, errors, t0, t1 = send_concurrent(target, s.bus_addr, items)
        ids = sorted(r["id"] for r in results if r)
        time.sleep(2.0)
        ctl = s.control_interface()
        try:
            dismissed = int(ctl.DismissAll())
        except Exception as exc:
            dismissed = f"error: {exc}"
        time.sleep(0.5)
        hist = read_history(s.history_path())
        hist_ids = sorted(int(h.get("id", -1)) for h in hist) if isinstance(hist, list) else None
        out["burst_same_app"] = {
            "sent": len(items),
            "replies": len([r for r in results if r]),
            "errors": errors,
            "call_wall_ms": round((t1 - t0) * 1000, 2),
            "call_latency_ms": summarize_values([r["send_ms"] for r in results if r]),
            "dismiss_all_card_count": dismissed,
            "expected_merged_cards": 1,
            "merged_single_card": dismissed == 1,
            "history_entries": len(hist) if isinstance(hist, list) else hist,
            "expected_history_entries": 30,
            "history_ids_match": hist_ids == ids if hist_ids is not None else False,
            "lost_notifications": 30 - len(hist_ids) if hist_ids is not None else None,
        }
    # 2. Mixed burst: 4 apps x 7 notifications simultaneously -> 4 merged cards, 28 rows.
    with IsolatedSession(target) as s:
        s.wait_ready()
        time.sleep(1.5)
        items = []
        for a in range(4):
            for j in range(7):
                items.append({"app": f"bench-mixed-{a}", "summary": f"mixed {a}-{j}",
                              "body": f"body {a}-{j}", "urgency": ["low", "normal", "critical"][j % 3]})
        results, errors, t0, t1 = send_concurrent(target, s.bus_addr, items)
        ids = sorted(r["id"] for r in results if r)
        time.sleep(2.0)
        ctl = s.control_interface()
        try:
            dismissed = int(ctl.DismissAll())
        except Exception as exc:
            dismissed = f"error: {exc}"
        time.sleep(0.5)
        hist = read_history(s.history_path())
        hist_ids = sorted(int(h.get("id", -1)) for h in hist) if isinstance(hist, list) else None
        out["burst_mixed"] = {
            "sent": len(items),
            "replies": len([r for r in results if r]),
            "errors": errors,
            "call_wall_ms": round((t1 - t0) * 1000, 2),
            "call_latency_ms": summarize_values([r["send_ms"] for r in results if r]),
            "dismiss_all_card_count": dismissed,
            "expected_merged_cards": 4,
            "merged_cards_match": dismissed == 4,
            "history_entries": len(hist) if isinstance(hist, list) else hist,
            "expected_history_entries": 28,
            "history_ids_match": hist_ids == ids if hist_ids is not None else False,
            "lost_notifications": 28 - len(hist_ids) if hist_ids is not None else None,
        }
    # 3. History capacity: 210 notifications -> bounded at HistoryLength (200), newest kept.
    with IsolatedSession(target) as s:
        s.wait_ready()
        time.sleep(1.5)
        iface = s.notify_interface()
        ids = []
        t0 = time.monotonic()
        for i in range(210):
            ids.append(int(notify_call(iface, "bench-cap", f"cap {i}", "body", tag=f"cap-{i}",
                                       expire=1000)))
        t1 = time.monotonic()
        time.sleep(2.0)
        hist = read_history(s.history_path())
        hist_ids = sorted(int(h.get("id", -1)) for h in hist) if isinstance(hist, list) else None
        expected_tail = sorted(ids[-200:])
        out["history_capacity"] = {
            "sent": 210,
            "history_entries": len(hist) if isinstance(hist, list) else hist,
            "expected_history_entries": 200,
            "capacity_respected": len(hist) == 200 if isinstance(hist, list) else False,
            "newest_200_kept": hist_ids == expected_tail if hist_ids is not None else False,
            "call_wall_ms": round((t1 - t0) * 1000, 2),
            "call_latency_ms": summarize_values([(t1 - t0) * 1000 / 210]),
        }
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", type=Path, default=ROOT / "build-local" / "glassosd",
                        help="daemon executable")
    parser.add_argument("--config-name", help="rc file name inside XDG_CONFIG_HOME")
    parser.add_argument("--data-dir", help="directory inside XDG_DATA_HOME holding history.json")
    parser.add_argument("--control-bus", help="control bus name")
    parser.add_argument("--control-iface", help="control interface name")
    parser.add_argument("--mode", choices=["cold-start", "idle", "latency", "load", "all"],
                        default="all")
    parser.add_argument("--cold-runs", type=int, default=10)
    parser.add_argument("--idle-runs", type=int, default=3)
    parser.add_argument("--idle-seconds", type=float, default=60.0)
    parser.add_argument("--latency-count", type=int, default=100)
    parser.add_argument("--latency-interval-ms", type=float, default=200.0)
    parser.add_argument("--out", type=Path, help="write JSON summary here")
    parser.add_argument("--timeout", type=float, default=20.0)
    args = parser.parse_args()
    target = Target(args.target, args.config_name, args.data_dir,
                    args.control_bus, args.control_iface)
    if not target.binary.exists():
        parser.error(f"target does not exist: {target.binary}")
    result = {
        "generated_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "target": str(target.binary),
        "host": {
            "hostname": os.uname().nodename,
            "kernel": os.uname().release,
            "machine": os.uname().machine,
            "wayland_display": os.environ.get("WAYLAND_DISPLAY"),
            "xdg_current_desktop": os.environ.get("XDG_CURRENT_DESKTOP"),
            "session_type": os.environ.get("XDG_SESSION_TYPE"),
            "page_cache_dropped": False,
            "page_cache_note": "not dropped: no root (would need sync + /proc/sys/vm/drop_caches)",
        },
    }
    modes = ["cold-start", "idle", "latency", "load"] if args.mode == "all" else [args.mode]
    for mode in modes:
        print(f"[measure] {mode} ...", flush=True)
        if mode == "cold-start":
            result["cold_start"] = measure_cold_start(target, args.cold_runs, args.timeout)
            print("  median", result["cold_start"]["median_ms"], "ms", flush=True)
        elif mode == "idle":
            result["idle_rss"] = measure_idle_rss(target, args.idle_runs, args.idle_seconds)
            print("  median", result["idle_rss"]["median_mib"], "MiB", flush=True)
        elif mode == "latency":
            result["latency"] = measure_latency(
                target, args.latency_count, args.latency_interval_ms / 1000.0)
            print("  P95", result["latency"]["p95_ms"], "ms", flush=True)
        elif mode == "load":
            result["load"] = measure_load(target)
            print("  load scenarios done", flush=True)
    text = json.dumps(result, ensure_ascii=False, indent=2)
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text + "\n")
        print(f"wrote {args.out}")
    else:
        print(text)


if __name__ == "__main__":
    main()
