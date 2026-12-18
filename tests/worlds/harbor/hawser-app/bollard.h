#ifndef BOLLARD_H
#define BOLLARD_H

#include "hawser.h"  // => import hawser-kit:include/hawser.h

struct bollard {
    const char *name;
    int load;
};

void make_fast(struct bollard *b, hawser_t *h);  // => ref ::bollard; ref hawser-kit:include/hawser.h::hawser_t

#endif
