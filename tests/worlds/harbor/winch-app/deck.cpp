#include "deck.h"  // => import deck.h

namespace deck {

int clamp(int value) {
    return value < 0 ? 0 : value;
}

Deck::Deck(std::string name) : name_(std::move(name)) {}  // => field deck.h::Deck.name_

void Deck::rig(winch::Drum &drum) {  // => ref winch-kit:include/winch/winch.h::Drum
    drums_.push_back(&drum);  // => field deck.h::Deck.drums_
    drum.haul(clamp(1));  // => call winch-kit:src/winch.cpp::Drum.haul; call ::clamp
}

}  // namespace deck
