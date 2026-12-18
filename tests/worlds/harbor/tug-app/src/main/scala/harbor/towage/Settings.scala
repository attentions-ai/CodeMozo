package harbor.towage

object Settings {
  def power: Int = sys.env("TUG_POWER").toInt  // => setting .env::TUG_POWER

  def crew: String = sys.env.getOrElse("TUG_CREW", "4")  // => setting .env::TUG_CREW

  def berth: Option[String] = sys.env.get("TUG_BERTH")  // => setting .env::TUG_BERTH

  def heavy: Boolean = sys.env.contains("TUG_HEAVY")  // => setting .env::TUG_HEAVY

  def home: String = System.getenv("TUG_HOME")  // => setting .env::TUG_HOME

  // A property of the Java machine, not a setting of the environment
  def log: String = sys.props("TUG_LOG")
}
