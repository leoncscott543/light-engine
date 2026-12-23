#ifndef LIGHT_IOS_H
#define LIGHT_IOS_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct LightIosHost LightIosHost;

#define LIGHT_IOS_SCREEN_LAUNCH 0
#define LIGHT_IOS_SCREEN_LAB 1
#define LIGHT_IOS_SCREEN_CLOSED 2
#define LIGHT_IOS_MAX_COLUMNS 240
#define LIGHT_IOS_MAX_ROWS 120

/* Serialize all calls on a host, including destruction. A null handle is safe. */
LightIosHost *light_ios_create(void);
void light_ios_destroy(LightIosHost *host);
uint8_t light_ios_screen(const LightIosHost *host);

/* Keys are a single Unicode scalar or a case-insensitive name such as Enter,
 * Escape, Left, PageUp, BackTab, Backspace, or Delete. A true result means the
 * input was dispatched. Coordinates are zero-based in the most recent frame. */
bool light_ios_key(LightIosHost *host, const char *key);
bool light_ios_tap(LightIosHost *host, uint16_t column, uint16_t row);
bool light_ios_scroll(LightIosHost *host, bool up);

/* An owned UTF-8 JSON frame, or null for an invalid handle, size, or failure.
 * The object has columns, rows, editing_query (bool), and cells.
 * Each cell has x, y, text, fg, bg,
 * bold, dim, italic, underline, and reverse. Coordinates are zero-based and
 * unstyled spaces are omitted. Reset colors are null and explicit colors are
 * uppercase #RRGGBB. Text is a grapheme and may span adjacent cells, so draw
 * backgrounds before text. Release the unchanged pointer with
 * light_ios_string_free, even after destroying host. */
char *light_ios_frame(LightIosHost *host, uint16_t columns, uint16_t rows);
void light_ios_string_free(char *frame);

#ifdef __cplusplus
}
#endif

#endif
