class PaintJob < ApplicationJob  # => inherits app/jobs/application_job.rb::ApplicationJob
  queue_as :default

  def perform(ship_id)
    ship_id
  end
end
