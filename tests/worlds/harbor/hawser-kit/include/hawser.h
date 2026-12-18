/* A hawser: the rope that holds a ship to a bollard. */
#ifndef HAWSER_H
#define HAWSER_H

#include "hawser_config.h"  // => import include/hawser_config.h

#ifdef __cplusplus
extern "C" {
#endif

#define HAWSER_MAX(a, b) ((a) > (b) ? (a) : (b))

typedef enum { HAWSER_NYLON, HAWSER_HEMP } hawser_kind;

typedef struct hawser {  // => ref ::hawser
    hawser_kind kind;  // => ref ::hawser_kind
    int length;
    struct hawser *spare;
    void (*on_fray)(struct hawser *h);
} hawser_t;

HAWSER_API hawser_t *hawser_new(hawser_kind kind, int length);  // => ref ::hawser_t; ref ::hawser_kind
HAWSER_API int hawser_pay(hawser_t *h, int out);  // => ref ::hawser_t
HAWSER_API void hawser_free(hawser_t *h);  // => ref ::hawser_t

#ifdef __cplusplus
}
#endif

#endif
