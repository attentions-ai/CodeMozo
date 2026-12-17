<?php

namespace Harbor\Anchor;

function weigh(Anchor $anchor): Anchor  // => ref src/Anchor.php::Anchor
{
    return $anchor->wind();  // => call src/Capstan.php::Capstan.wind
}
