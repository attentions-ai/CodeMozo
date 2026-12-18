#include <iostream>
#include "deck.h"  // => import deck.h

using namespace winch;

static int pull_all(std::vector<Drum *> &drums) {  // => ref winch-kit:include/winch/winch.h::Drum
    int total = 0;
    for (auto *d : drums)
        total += d->haul(2);  // => call winch-kit:src/winch.cpp::Drum.haul
    return total;
}

int main() {
    auto drum = Drum::make(3);  // => call winch-kit:src/winch.cpp::Drum.make
    auto power = std::make_unique<PowerDrum>(4, 2);  // => ref winch-kit:include/winch/winch.h::PowerDrum; call winch-kit:src/winch.cpp::PowerDrum.constructor
    std::vector<Drum *> drums{drum.get(), power.get()};  // => ref winch-kit:include/winch/winch.h::Drum
    deck::Deck fore("fore");  // => ref deck.h::Deck; call deck.cpp::Deck.constructor
    fore.rig(*power);  // => call deck.cpp::Deck.rig
    std::cout << fore.name() << pull_all(drums) << "\n";  // => call deck.h::Deck.name; call ::pull_all
    std::cout << strongest(drums)->turns() << "\n";  // => call winch-kit:src/winch.cpp::strongest; call winch-kit:include/winch/winch.h::Drum.turns
    return detail::clamp(5, 3) + deck::clamp(-1);  // => call winch-kit:src/clamp.cpp::clamp; call deck.cpp::clamp
}
