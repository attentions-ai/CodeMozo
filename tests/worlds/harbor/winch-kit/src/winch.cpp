#include "winch/winch.h"  // => import include/winch/winch.h

namespace winch {

Drum::Drum(int turns) : turns_(turns) {}  // => field include/winch/winch.h::Drum.turns_

int Drum::haul(int pull) {
    turns_ += detail::clamp(pull, 10);  // => field include/winch/winch.h::Drum.turns_; call src/clamp.cpp::clamp
    return turns_;  // => field include/winch/winch.h::Drum.turns_
}

std::unique_ptr<Drum> Drum::make(int turns) {  // => ref include/winch/winch.h::Drum
    return std::make_unique<Drum>(turns);  // => ref include/winch/winch.h::Drum; call ::Drum.constructor
}

PowerDrum::PowerDrum(int turns, int power) : Drum(turns), power_(power) {  // => ref include/winch/winch.h::Drum; call ::Drum.constructor; field include/winch/winch.h::PowerDrum.power_
    gear_ = Gear::High;  // => field include/winch/winch.h::Drum.gear_; ref include/winch/winch.h::Gear; field include/winch/winch.h::Gear.High
}

int PowerDrum::haul(int pull) {  // => overrides ::Drum.haul
    return Drum::haul(pull * power_);  // => call ::Drum.haul; field include/winch/winch.h::PowerDrum.power_
}

Drum *strongest(const std::vector<Drum *> &drums) {  // => ref include/winch/winch.h::Drum
    Drum *best = nullptr;  // => ref include/winch/winch.h::Drum
    for (Drum *d : drums) {  // => ref include/winch/winch.h::Drum
        if (!best || d->turns() > best->turns())  // => call include/winch/winch.h::Drum.turns
            best = d;
    }
    return best;
}

}  // namespace winch
