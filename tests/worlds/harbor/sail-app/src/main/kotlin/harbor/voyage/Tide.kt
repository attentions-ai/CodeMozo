package harbor.voyage

fun tideHour(): String? = System.getenv("TIDE_HOUR")  // => setting .env::TIDE_HOUR

fun tideUnset(): String? = System.getenv("TIDE_UNSET")
