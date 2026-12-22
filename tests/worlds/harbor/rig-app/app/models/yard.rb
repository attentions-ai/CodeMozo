class Yard
  def refit(ship_id)
    RigWorker.perform_async(ship_id)  # => queue app/workers/rig_worker.rb::RigWorker.perform
    RigWorker.perform_in(300, ship_id)  # => queue app/workers/rig_worker.rb::RigWorker.perform
    PaintJob.perform_later(ship_id)  # => queue app/jobs/paint_job.rb::PaintJob.perform
    PaintJob.set(wait: 60).perform_later(ship_id)  # => queue app/jobs/paint_job.rb::PaintJob.perform
    Derrick.perform_async(ship_id)  # => call app/models/derrick.rb::Derrick.self.perform_async
    Gantry.perform_later(ship_id)
    SweepWorker.perform_async(ship_id)  # => queue app/workers/rig_worker.rb::SweepWorker.each_iteration
    # A job of a library that was not read
    Searchlight::ReindexJob.perform_later(ship_id)
  end

  # Which job it is depends on a value.
  def refit_with(job_class, ship_id)
    job_class.perform_later(ship_id)  # ??
    job_class.set(wait: 60).perform_later(ship_id)  # ??
  end
end
