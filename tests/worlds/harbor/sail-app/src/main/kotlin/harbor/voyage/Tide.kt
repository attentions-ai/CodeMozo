package harbor.voyage

fun tideHour(): String? = System.getenv("TIDE_HOUR")  // => setting .env::TIDE_HOUR

fun tidePort(): String? = System.getenv()["TIDE_PORT"]  // => setting .env::TIDE_PORT

fun tideUnset(): String? = System.getenv("TIDE_UNSET")
