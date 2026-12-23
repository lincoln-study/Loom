#include <CoreFoundation/CoreFoundation.h>
#include <stdint.h>
#include <stdbool.h>
#include <stdlib.h>

bool loom_gpui_v1(uint32_t side, float radius, float width, uint32_t top, uint32_t bottom,
                  uint32_t count, float (*angle)(uint32_t), void (*pixel)(uint32_t, uint32_t));

#include "BridgeV2.h"

bool loom_gpui_v2_stage(LoomSurface surface, LoomBytes frame, LoomPictures pictures);
static inline LoomBytes loom_bytes(CFDataRef data) {
    return (LoomBytes){CFDataGetBytePtr(data), (size_t)CFDataGetLength(data)};
}
static inline LoomPictures loom_open(CFArrayRef pictures) {
    size_t count = (size_t)CFArrayGetCount(pictures);
    LoomBytes *views = malloc((count + 1) * sizeof(LoomBytes));
    for (size_t i = 0; i < count; i++) views[i] = loom_bytes(CFArrayGetValueAtIndex(pictures, (CFIndex)i));
    return (LoomPictures){views, count};
}
static inline void loom_close(LoomPictures views) { free((void *)views.data); }
static inline bool loom_gpui_v2_submit(LoomSurface surface, CFDataRef frame, CFArrayRef pictures) {
    LoomPictures views = loom_open(pictures);
    bool ok = loom_gpui_v2(surface, loom_bytes(frame), views);
    loom_close(views);
    return ok;
}
static inline bool loom_gpui_v2_resources(LoomSurface surface, CFDataRef frame, CFArrayRef pictures) {
    LoomPictures views = loom_open(pictures);
    bool ok = loom_gpui_v2_stage(surface, loom_bytes(frame), views);
    loom_close(views);
    return ok;
}
static inline bool loom_gpui_v2_readback(uint32_t widthPx, uint32_t heightPx, float scale, CFDataRef frame,
                                         CFArrayRef pictures, uint8_t *bgra, size_t capacity) {
    LoomPictures views = loom_open(pictures);
    bool ok = loom_gpui_v2_render(widthPx, heightPx, scale, loom_bytes(frame), views, (LoomOutput){bgra, capacity});
    loom_close(views);
    return ok;
}
