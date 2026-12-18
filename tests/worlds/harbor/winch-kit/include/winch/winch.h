// A winch: the drum a crew turns to haul a rope in.
#pragma once

#include <memory>
#include <vector>

#define WINCH_BEGIN namespace winch {
#define WINCH_END }
#define WINCH_NODISCARD [[nodiscard]]

WINCH_BEGIN

enum class Gear { Low, High };

class Drum {
public:
    explicit Drum(int turns);
    virtual ~Drum() = default;
    virtual int haul(int pull);
    int turns() const { return turns_; }  // => field ::Drum.turns_
    WINCH_NODISCARD static std::unique_ptr<Drum> make(int turns);  // => ref ::Drum

protected:
    int turns_;
    Gear gear_ = Gear::Low;  // => ref ::Gear; field ::Gear.Low
};

class PowerDrum : public Drum {  // => inherits ::Drum
public:
    PowerDrum(int turns, int power);
    int haul(int pull) override;

private:
    int power_;
};

Drum *strongest(const std::vector<Drum *> &drums);  // => ref ::Drum

namespace detail {
int clamp(int value, int most);
}

WINCH_END
