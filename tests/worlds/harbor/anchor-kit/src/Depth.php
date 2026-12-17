<?php

namespace Harbor\Anchor;

enum Depth: int
{
    case Shallow = 5;
    case Deep = 50;

    public function fathoms(): int
    {
        return intdiv($this->value, 2);
    }
}
