#pragma once

#include <string>
#include "winch/winch.h"  // => import winch-kit:include/winch/winch.h

namespace deck {

// The deck's own clamp, which is not the winch's.
int clamp(int value);

class Deck {
public:
    explicit Deck(std::string name);
    void rig(winch::Drum &drum);  // => ref winch-kit:include/winch/winch.h::Drum
    const std::string &name() const { return name_; }  // => field ::Deck.name_

private:
    std::string name_;
    std::vector<winch::Drum *> drums_;  // => ref winch-kit:include/winch/winch.h::Drum
};

}  // namespace deck
