/* SPDX-FileCopyrightText: 2026 notihub contributors */
/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Prints CLOCK_MONOTONIC immediately before a synchronous wl_display roundtrip.
 * Used by tools/bench/measure.py to convert libwayland debug timestamps
 * (printed by WINIT/dlopened libwayland when WAYLAND_DEBUG=1) to the
 * monotonic clock the benchmark harness uses. */
#include <stdio.h>
#include <time.h>
#include <wayland-client.h>

int main(void)
{
    struct wl_display *display = wl_display_connect(NULL);
    if (!display)
        return 1;
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    printf("%ld.%09ld\n", (long)ts.tv_sec, (long)ts.tv_nsec);
    fflush(stdout);
    wl_display_roundtrip(display);
    wl_display_disconnect(display);
    return 0;
}
