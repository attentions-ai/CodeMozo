<?php

namespace Harbor\Deck;

function tide_hour(): string
{
    return getenv('TIDE_HOUR');  // => setting .env::TIDE_HOUR
}

function tide_name(): string
{
    return $_ENV['TIDE_NAME'] . env('TIDE_MODE');  // => setting .env::TIDE_NAME; setting .env::TIDE_MODE
}

function tide_unset(): string
{
    return getenv('TIDE_UNSET');
}
