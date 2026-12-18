#include <stdlib.h>

const char *tide_hour(void) {
    return getenv("TIDE_HOUR");  // => setting .env::TIDE_HOUR
}

const char *tide_unset(void) {
    return getenv("TIDE_UNSET");
}
