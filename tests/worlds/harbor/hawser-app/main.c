#include <stdio.h>
#include "hawser.h"  // => import hawser-kit:include/hawser.h
#include "bollard.h"  // => import bollard.h

extern int hawser_splice(hawser_t *h);  // => ref hawser-kit:include/hawser.h::hawser_t

static void report(const hawser_t *h) {  // => ref hawser-kit:include/hawser.h::hawser_t
    printf("%d\n", h->length);  // => field hawser-kit:include/hawser.h::hawser.length
}

int main(void) {
    hawser_t *h = hawser_new(HAWSER_NYLON, 40);  // => ref hawser-kit:include/hawser.h::hawser_t; call hawser-kit:src/hawser.c::hawser_new; ref hawser-kit:include/hawser.h::HAWSER_NYLON
    struct bollard b = { "north", 0 };  // => ref bollard.h::bollard
    make_fast(&b, h);  // => call bollard.c::make_fast
    hawser_pay(h, 10);  // => call hawser-kit:src/hawser.c::hawser_pay
    hawser_splice(h);  // => call hawser-kit:src/splice.c::hawser_splice
    hawser_whip(h);  // => call hawser-kit:src/splice.c::hawser_whip
    report(h);  // => call ::report
    hawser_free(h);  // => call hawser-kit:src/hawser.c::hawser_free
    return 0;
}
