#include "hawser.h"  // => import include/hawser.h

/* Not in the header: code that wants it declares it itself. */

static int check(hawser_t *h) {  // => ref include/hawser.h::hawser_t
    return h->spare != NULL;  // => field include/hawser.h::hawser.spare
}

int hawser_splice(hawser_t *h) {  // => ref include/hawser.h::hawser_t
    if (check(h))  // => call ::check
        return 0;
    h->spare = hawser_new(h->kind, h->length);  // => field include/hawser.h::hawser.spare; call src/hawser.c::hawser_new; field include/hawser.h::hawser.kind; field include/hawser.h::hawser.length
    return 1;
}

void hawser_whip(hawser_t *h) {  // => ref include/hawser.h::hawser_t
    hawser_pay(h, 1);  // => call src/hawser.c::hawser_pay
}
