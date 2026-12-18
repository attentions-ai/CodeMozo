#include "winch/winch.h"  // => import include/winch/winch.h

namespace winch::detail {

int clamp(int value, int most) {
    return value > most ? most : value;
}

}  // namespace winch::detail
