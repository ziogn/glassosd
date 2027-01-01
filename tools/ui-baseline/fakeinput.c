/* ui-baseline helper: drive a nested KWin over org_kde_kwin_fake_input.
 * Usage: fakeinput <command>...
 *   move X Y | click X Y | rclick X Y | key EVDEV_CODE | keydown C | keyup C
 *   type TEXT | wheel STEPS | sleep MS
 * Coordinates are logical virtual-screen pixels. Only for isolated nested sessions. */
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <linux/input-event-codes.h>
#include "fake-input-client-protocol.h"

static struct org_kde_kwin_fake_input *fi;
static struct wl_seat *seat;
static struct wl_display *display;

static void reg_global(void *data, struct wl_registry *reg, uint32_t name,
                       const char *iface, uint32_t version) {
    (void)data;
    if (strcmp(iface, "org_kde_kwin_fake_input") == 0) {
        uint32_t v = version < 6 ? version : 6;
        fi = wl_registry_bind(reg, name, &org_kde_kwin_fake_input_interface, v);
    } else if (strcmp(iface, "wl_seat") == 0) {
        seat = wl_registry_bind(reg, name, &wl_seat_interface, version < 7 ? version : 7);
    }
}
static void reg_remove(void *data, struct wl_registry *reg, uint32_t name) { (void)data; (void)reg; (void)name; }
static const struct wl_registry_listener reg_listener = { reg_global, reg_remove };

static void roundtrip(void) { wl_display_roundtrip(display); }
static void msleep(int ms) { usleep((useconds_t)ms * 1000); }

static void button(uint32_t b, uint32_t state) {
    org_kde_kwin_fake_input_button(fi, b, state);
    roundtrip();
    msleep(30);
}
static void click(int x, int y, uint32_t b) {
    org_kde_kwin_fake_input_pointer_motion_absolute(fi, wl_fixed_from_double(x), wl_fixed_from_double(y));
    roundtrip(); msleep(80);
    button(b, 1); button(b, 0);
}
static void keycode(uint32_t code, uint32_t state) {
    if (org_kde_kwin_fake_input_get_version(fi) >= 4) {
        org_kde_kwin_fake_input_keyboard_key(fi, code, state);
    } else {
        /* fallback: fake_input v1 has no keyboard request */
        fprintf(stderr, "fake_input lacks keyboard_key\n");
    }
    roundtrip(); msleep(25);
}
static const struct { char ch; uint32_t code; int shift; } keymap[] = {
    {'a', KEY_A, 0}, {'b', KEY_B, 0}, {'c', KEY_C, 0}, {'d', KEY_D, 0},
    {'e', KEY_E, 0}, {'f', KEY_F, 0}, {'g', KEY_G, 0}, {'h', KEY_H, 0},
    {'i', KEY_I, 0}, {'j', KEY_J, 0}, {'k', KEY_K, 0}, {'l', KEY_L, 0},
    {'m', KEY_M, 0}, {'n', KEY_N, 0}, {'o', KEY_O, 0}, {'p', KEY_P, 0},
    {'q', KEY_Q, 0}, {'r', KEY_R, 0}, {'s', KEY_S, 0}, {'t', KEY_T, 0},
    {'u', KEY_U, 0}, {'v', KEY_V, 0}, {'w', KEY_W, 0}, {'x', KEY_X, 0},
    {'y', KEY_Y, 0}, {'z', KEY_Z, 0},
    {'A', KEY_A, 1}, {'B', KEY_B, 1}, {'C', KEY_C, 1}, {'D', KEY_D, 1},
    {'E', KEY_E, 1}, {'F', KEY_F, 1}, {'G', KEY_G, 1}, {'H', KEY_H, 1},
    {'I', KEY_I, 1}, {'J', KEY_J, 1}, {'K', KEY_K, 1}, {'L', KEY_L, 1},
    {'M', KEY_M, 1}, {'N', KEY_N, 1}, {'O', KEY_O, 1}, {'P', KEY_P, 1},
    {'Q', KEY_Q, 1}, {'R', KEY_R, 1}, {'S', KEY_S, 1}, {'T', KEY_T, 1},
    {'U', KEY_U, 1}, {'V', KEY_V, 1}, {'W', KEY_W, 1}, {'X', KEY_X, 1},
    {'Y', KEY_Y, 1}, {'Z', KEY_Z, 1},
    {'1', KEY_1, 0}, {'2', KEY_2, 0}, {'3', KEY_3, 0}, {'4', KEY_4, 0},
    {'5', KEY_5, 0}, {'6', KEY_6, 0}, {'7', KEY_7, 0}, {'8', KEY_8, 0},
    {'9', KEY_9, 0}, {'0', KEY_0, 0}, {'-', KEY_MINUS, 0}, {'_', KEY_MINUS, 1},
    {'=', KEY_EQUAL, 0}, {'+', KEY_EQUAL, 1}, {'[', KEY_LEFTBRACE, 0}, {']', KEY_RIGHTBRACE, 0},
    {';', KEY_SEMICOLON, 0}, {':', KEY_SEMICOLON, 1}, {'\'', KEY_APOSTROPHE, 0},
    {',', KEY_COMMA, 0}, {'.', KEY_DOT, 0}, {'/', KEY_SLASH, 0}, {'?', KEY_SLASH, 1},
    {' ', KEY_SPACE, 0}, {'@', KEY_2, 1}, {0, 0, 0}
};

static void type_char(char c) {
    uint32_t code = 0; int shift = 0;
    for (int i = 0; keymap[i].ch; i++) if (keymap[i].ch == c) { code = keymap[i].code; shift = keymap[i].shift; break; }
    if (!code) { fprintf(stderr, "unmapped char %c\n", c); return; }
    if (shift) keycode(KEY_LEFTSHIFT, 1);
    keycode(code, 1); keycode(code, 0);
    if (shift) keycode(KEY_LEFTSHIFT, 0);
}

int main(int argc, char **argv) {
    display = wl_display_connect(NULL);
    if (!display) { fprintf(stderr, "cannot connect to wayland\n"); return 2; }
    struct wl_registry *reg = wl_display_get_registry(display);
    wl_registry_add_listener(reg, &reg_listener, NULL);
    roundtrip(); roundtrip();
    if (!fi) { fprintf(stderr, "org_kde_kwin_fake_input not advertised\n"); return 3; }
    org_kde_kwin_fake_input_authenticate(fi, "ui-baseline", "screenshot automation");
    roundtrip(); msleep(100);
    for (int i = 1; i < argc; i++) {
        const char *cmd = argv[i];
        if (!strcmp(cmd, "move") && i + 2 < argc) {
            org_kde_kwin_fake_input_pointer_motion_absolute(fi, wl_fixed_from_double(atof(argv[i+1])), wl_fixed_from_double(atof(argv[i+2])));
            roundtrip(); msleep(80); i += 2;
        } else if (!strcmp(cmd, "click") && i + 2 < argc) {
            click(atoi(argv[i+1]), atoi(argv[i+2]), BTN_LEFT); i += 2;
        } else if (!strcmp(cmd, "rclick") && i + 2 < argc) {
            click(atoi(argv[i+1]), atoi(argv[i+2]), BTN_RIGHT); i += 2;
        } else if (!strcmp(cmd, "key") && i + 1 < argc) {
            uint32_t k = (uint32_t)atoi(argv[i+1]); keycode(k, 1); keycode(k, 0); i += 1;
        } else if (!strcmp(cmd, "keydown") && i + 1 < argc) {
            keycode((uint32_t)atoi(argv[i+1]), 1); i += 1;
        } else if (!strcmp(cmd, "keyup") && i + 1 < argc) {
            keycode((uint32_t)atoi(argv[i+1]), 0); i += 1;
        } else if (!strcmp(cmd, "type") && i + 1 < argc) {
            for (const char *p = argv[i+1]; *p; p++) type_char(*p); i += 1;
        } else if (!strcmp(cmd, "wheel") && i + 1 < argc) {
            org_kde_kwin_fake_input_axis(fi, WL_POINTER_AXIS_VERTICAL_SCROLL, wl_fixed_from_double(atof(argv[i+1])));
            roundtrip(); msleep(100); i += 1;
        } else if (!strcmp(cmd, "sleep") && i + 1 < argc) {
            msleep(atoi(argv[i+1])); i += 1;
        } else {
            fprintf(stderr, "unknown/incomplete command: %s\n", cmd); return 4;
        }
    }
    wl_display_roundtrip(display);
    return 0;
}
