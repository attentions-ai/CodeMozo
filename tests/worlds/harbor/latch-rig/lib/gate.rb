require_relative "bolt"

class Gate
  def open
    bolt = Bolt.new  # => call lib/bolt.rb::Bolt
    bolt.send(:slide, 2)  # => call lib/bolt.rb::Bolt.slide
    bolt.public_send(:lift)  # => call lib/bolt.rb::Bolt.lift
    bolt.__send__("lift")  # => call lib/bolt.rb::Bolt.lift
  end

  # The name of the method is made when the code runs.
  def any(name)
    bolt = Bolt.new  # => call lib/bolt.rb::Bolt
    bolt.send(name)  # ??
  end

  # A method that the class does not have is not linked.
  def none
    bolt = Bolt.new  # => call lib/bolt.rb::Bolt
    bolt.send(:drop)  # ??
  end
end
