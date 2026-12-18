#include <cstdlib>

const char *tide_hour() {
    return std::getenv("TIDE_HOUR");  // => setting .env::TIDE_HOUR
}

const char *tide_unset() {
    return std::getenv("TIDE_UNSET");
}
