package harbor.voyage

import org.springframework.beans.factory.annotation.Value
import org.springframework.boot.context.properties.ConfigurationProperties

@ConfigurationProperties("sail")
data class SailSettings(val mastHeight: Int, val cloth: String)  // => setting src/main/resources/application.properties::sail.mast-height; setting src/main/resources/application.properties::sail.cloth

class Rigger(@Value("\${sail.cloth}") val cloth: String)  // => setting src/main/resources/application.properties::sail.cloth
