#include <stdbool.h>

typedef struct Overlay Overlay;
Overlay *scene_create(void *layer, float width, float height, float scale);
bool scene_draw(Overlay *overlay, float time, float since_ready, float sweep);
