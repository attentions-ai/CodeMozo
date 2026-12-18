#include "bollard.h"  // => import bollard.h

void make_fast(struct bollard *b, hawser_t *h) {  // => ref bollard.h::bollard; ref hawser-kit:include/hawser.h::hawser_t
    b->load += h->length;  // => field bollard.h::bollard.load; field hawser-kit:include/hawser.h::hawser.length
    if (h->on_fray)  // => field hawser-kit:include/hawser.h::hawser.on_fray
        h->on_fray(h);  // => field hawser-kit:include/hawser.h::hawser.on_fray
}
