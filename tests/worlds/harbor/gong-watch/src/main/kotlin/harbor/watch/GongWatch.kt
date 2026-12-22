package harbor.watch

import org.springframework.kafka.annotation.KafkaListener

class GongWatch {
    @KafkaListener(topics = ["gong.cast"])
    fun onCast(message: String) {
    }
}
