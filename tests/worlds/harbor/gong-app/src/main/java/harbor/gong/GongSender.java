package harbor.gong;

import org.springframework.amqp.rabbit.core.RabbitTemplate;
import org.springframework.kafka.core.KafkaTemplate;

public class GongSender {
    private final KafkaTemplate<String, String> kafkaTemplate;
    private final RabbitTemplate rabbitTemplate;
    private final GongLog log = new GongLog();  // => call src/main/java/harbor/gong/GongLog.java::GongLog; ref src/main/java/harbor/gong/GongLog.java::GongLog

    public GongSender(KafkaTemplate<String, String> kafkaTemplate, RabbitTemplate rabbitTemplate) {
        this.kafkaTemplate = kafkaTemplate;  // => field ::GongSender.kafkaTemplate
        this.rabbitTemplate = rabbitTemplate;  // => field ::GongSender.rabbitTemplate
    }

    public void ring(String name) {
        kafkaTemplate.send(Topics.RUNG, "one");  // => queue src/main/java/harbor/gong/GongListener.java::GongListener.onRung; field ::GongSender.kafkaTemplate; field src/main/java/harbor/gong/Topics.java::Topics.RUNG; ref src/main/java/harbor/gong/Topics.java::Topics
        kafkaTemplate.send("gong.cast", "key", "two");  // => queue src/main/java/harbor/gong/GongListener.java::GongListener.onCast; queue gong-watch:src/main/kotlin/harbor/watch/GongWatch.kt::GongWatch.onCast; field ::GongSender.kafkaTemplate
        // The name is made when the code runs.
        kafkaTemplate.send("gong." + name, "three");  // => field ::GongSender.kafkaTemplate ??
        kafkaTemplate.send(name, "four");  // => field ::GongSender.kafkaTemplate ??
        // Nobody that was read listens to this topic.
        kafkaTemplate.send("gong.sold", "five");  // => field ::GongSender.kafkaTemplate
        // A topic of Kafka is no queue of RabbitMQ.
        kafkaTemplate.send("gong.polish", "six");  // => field ::GongSender.kafkaTemplate
        // A class of the code with a `send` of its own
        log.send("gong.cast", "seven");  // => call src/main/java/harbor/gong/GongLog.java::GongLog.send; field ::GongSender.log
    }

    public void polish() {
        rabbitTemplate.convertAndSend(Topics.POLISH, "one");  // => queue src/main/java/harbor/gong/GongListener.java::GongListener.onPolish; field ::GongSender.rabbitTemplate; field src/main/java/harbor/gong/Topics.java::Topics.POLISH; ref src/main/java/harbor/gong/Topics.java::Topics
        // The exchange `""` sends to the queue that the key names.
        rabbitTemplate.convertAndSend("", Topics.POLISH, "three");  // => queue src/main/java/harbor/gong/GongListener.java::GongListener.onPolish; field ::GongSender.rabbitTemplate; field src/main/java/harbor/gong/Topics.java::Topics.POLISH; ref src/main/java/harbor/gong/Topics.java::Topics
        // The last argument changes the message before it goes: it is no part of the address.
        rabbitTemplate.convertAndSend(Topics.POLISH, "four", m -> m);  // => queue src/main/java/harbor/gong/GongListener.java::GongListener.onPolish; field ::GongSender.rabbitTemplate; field src/main/java/harbor/gong/Topics.java::Topics.POLISH; ref src/main/java/harbor/gong/Topics.java::Topics
        // The template's own settings say where a message with no address goes.
        rabbitTemplate.convertAndSend("five");  // => field ::GongSender.rabbitTemplate ??
        // Through an exchange: which queue gets it is said where the queue is bound, which is not read.
        rabbitTemplate.convertAndSend("gong.exchange", "gong.polish", "two");  // => field ::GongSender.rabbitTemplate ??
    }
}
