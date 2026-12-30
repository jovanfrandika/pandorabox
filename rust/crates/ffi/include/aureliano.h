// The engine for C and Swift. Answers belong to the caller: give each one back
// with pandora_free. Every function can be called from any thread.
#pragma once
#include <stddef.h>
#include <stdint.h>

typedef struct {
  uint8_t *_Nullable ptr;
  size_t len;
} PandoraBytes;

void pandora_free(uint8_t *_Nullable ptr, size_t len);

/// A question as JSON in, the answer as JSON out: see src/ask.rs.
void pandora_ask(const uint8_t *_Nonnull ptr, size_t len, PandoraBytes *_Nonnull out);

/// A finished look (JSON) for a photo of w x h, as floats for a shader: see Look::numbers.
void pandora_look(const uint8_t *_Nonnull ptr, size_t len, size_t w, size_t h, PandoraBytes *_Nonnull out);

/// The surroundings maps of w x h pixels of RGBA, as floats: see Surroundings::numbers.
void pandora_maps(const uint8_t *_Nonnull rgba, size_t w, size_t h, PandoraBytes *_Nonnull out);
