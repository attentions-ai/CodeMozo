#include <stdlib.h>
#include "hawser.h"  // => import include/hawser.h

#define until(c) while (!(c))

local int check(int v) {
    return v < 0 ? 0 : v;
}

hawser_t *hawser_new(hawser_kind kind, int length) {  // => ref include/hawser.h::hawser_t; ref include/hawser.h::hawser_kind
    hawser_t *h = malloc(sizeof(hawser_t));  // => ref include/hawser.h::hawser_t
    h->kind = kind;  // => field include/hawser.h::hawser.kind
    h->length = check(length);  // => field include/hawser.h::hawser.length; call ::check
    h->spare = NULL;  // => field include/hawser.h::hawser.spare
    h->on_fray = NULL;  // => field include/hawser.h::hawser.on_fray
    return h;
}

int hawser_pay(hawser_t *h, int out) {  // => ref include/hawser.h::hawser_t
    int paid = 0;
    do {
        paid += 1;
        h->length -= 1;  // => field include/hawser.h::hawser.length
    } until (h->length == 0 || paid == out);  // => call ::until; field include/hawser.h::hawser.length
    return HAWSER_MAX(paid, 0);  // => call include/hawser.h::HAWSER_MAX
}

void hawser_free(hawser_t *h) {  // => ref include/hawser.h::hawser_t
    free(h);
}
