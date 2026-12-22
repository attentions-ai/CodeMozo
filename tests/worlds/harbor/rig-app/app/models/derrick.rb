# No job: it has a `perform_async` of its own.
class Derrick
  def self.perform_async(ship_id)
    new.perform(ship_id)  # => call ::Derrick; call ::Derrick.perform
  end

  def perform(ship_id)
    ship_id
  end
end

# No job either, and nothing says what its `perform_later` is.
class Gantry
  def perform(ship_id)
    ship_id
  end
end
