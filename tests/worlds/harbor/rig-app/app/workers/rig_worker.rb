class RigWorker
  include Sidekiq::Worker

  def perform(ship_id)
    ship_id
  end

  # A job that puts itself in the queue again
  def again(ship_id)
    self.class.perform_in(60, ship_id)  # => queue ::RigWorker.perform
  end
end

# A job in steps: Sidekiq calls `each_iteration` for each one.
class SweepWorker
  include Sidekiq::IterableJob

  def build_enumerator(deck_id, cursor:)
    deck_id
  end

  def each_iteration(plank, deck_id)
    plank
  end
end
