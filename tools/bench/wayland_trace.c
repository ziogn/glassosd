/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Traces wl_surface attach/commit by interposing the libwayland variadic
   marshalling entry point. Timestamps use CLOCK_MONOTONIC in the client. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static int trace_fd = -1;
static void trace_open(void) {
  if (trace_fd >= 0) return;
  const char *path = getenv("WL_TRACE_LOG");
  trace_fd = path ? open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600) : -1;
}
static void trace_event(char tag, void *surface) {
  trace_open();
  if (trace_fd < 0) return;
  struct timespec ts;
  clock_gettime(CLOCK_MONOTONIC, &ts);
  char buf[96];
  int n = snprintf(buf, sizeof buf, "%c %.6f %p\n", tag, ts.tv_sec + ts.tv_nsec / 1e9, surface);
  if (n > 0) { ssize_t ignored = write(trace_fd, buf, (size_t)n); (void)ignored; }
}

extern const char *wl_proxy_get_class(void *proxy);
typedef void *(*marshal_fn)(void *, uint32_t, const void *, uint32_t, uint32_t, ...);

void *wl_proxy_marshal_flags(void *proxy, uint32_t opcode, const void *iface,
                             uint32_t version, uint32_t flags, ...) {
  static marshal_fn real;
  if (!real) real = (marshal_fn)dlsym(RTLD_NEXT, "wl_proxy_marshal_flags");
  void *apply_args = __builtin_apply_args();
  const char *cls = wl_proxy_get_class(proxy);
  if (cls && strcmp(cls, "wl_surface") == 0) {
    if (opcode == 1) trace_event('A', proxy);
    else if (opcode == 6) trace_event('C', proxy);
  }
  void *ret = __builtin_apply((void (*)())real, apply_args, 256);
  return *(void **)ret;
}
