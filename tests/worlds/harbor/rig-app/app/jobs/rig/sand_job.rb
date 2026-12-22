class Rig::SandJob < ApplicationJob  # => inherits app/jobs/application_job.rb::ApplicationJob
  def perform(ship_id)
    # The job puts itself in again. The map keeps no link from a function to itself.
    self.class.perform_later(ship_id - 1) if ship_id > 1
    later(ship_id)  # => call ::Rig.SandJob.later
  end

  def later(ship_id)
    self.class.set(wait: 60).perform_later(ship_id)  # => queue ::Rig.SandJob.perform
  end
end
