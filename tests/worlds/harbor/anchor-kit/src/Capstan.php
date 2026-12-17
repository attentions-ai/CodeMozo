<?php

namespace Harbor\Anchor;

trait Capstan
{
    public function haul(int $links): self  // => ref ::Capstan
    {
        return $this;
    }

    public function wind(): static  // => ref ::Capstan
    {
        return $this->haul(1);  // => call ::Capstan.haul
    }
}
