<?php

namespace Harbor\Anchor;

interface Chain
{
    public function haul(int $links): self;  // => ref ::Chain
}
