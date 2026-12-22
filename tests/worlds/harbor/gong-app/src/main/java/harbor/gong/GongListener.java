package harbor.gong;

import org.springframework.amqp.rabbit.annotation.RabbitListener;
import org.springframework.kafka.annotation.KafkaListener;

public class GongListener {
    @KafkaListener(topics = Topics.RUNG, groupId = "gong")  // => field src/main/java/harbor/gong/Topics.java::Topics.RUNG; ref src/main/java/harbor/gong/Topics.java::Topics
    public void onRung(String message) {
    }

    @KafkaListener(topics = {"gong.cast", "gong.cracked"})
    public void onCast(String message) {
    }

    // A setting gives the name of the topic, and the running system can give another.
    @KafkaListener(topics = "${gong.topics.tolled}")  // ??
    public void onTolled(String message) {
    }

    @RabbitListener(queues = Topics.POLISH)  // => field src/main/java/harbor/gong/Topics.java::Topics.POLISH; ref src/main/java/harbor/gong/Topics.java::Topics
    public void onPolish(String message) {
    }
}
