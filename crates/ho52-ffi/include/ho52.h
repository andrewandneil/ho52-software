/* C API for the ho52 Rust driver (Hanmatek HO52 / Owon HDS200 oscilloscopes).
 *
 * Strings returned are UTF-8, NUL-terminated and owned by the caller: free
 * them with ho52_free_string(). On failure a function returns NULL (or -1)
 * and, when err is not NULL, stores a message in *err for the caller to free.
 * A handle must not be used from two threads at once. */
#ifndef HO52_H
#define HO52_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct Ho52Scope Ho52Scope;

char *ho52_list_json(char **err);

Ho52Scope *ho52_open(const char *serial /* NULL = first found */, char **err);
void ho52_close(Ho52Scope *s);
void ho52_set_timeout_ms(Ho52Scope *s, uint32_t ms);

int ho52_send(Ho52Scope *s, const char *cmd, char **err);
char *ho52_query(Ho52Scope *s, const char *cmd, char **err);
char *ho52_capture_json(Ho52Scope *s, char **err);
/* The scope's own screen as BMP. Firmware V8.6.4 never answers this. */
uint8_t *ho52_screenshot(Ho52Scope *s, size_t *len, char **err);

/* Draw a capture (JSON from ho52_capture_json) as a PNG; title may be NULL.
 * Free the result with ho52_free_bytes(). Needs no scope. */
uint8_t *ho52_render_png(const char *capture_json, uint32_t width, uint32_t height,
                         const char *title, size_t *len, char **err);

void ho52_free_bytes(uint8_t *p, size_t len);
void ho52_free_string(char *p);

#ifdef __cplusplus
}
#endif

#endif
