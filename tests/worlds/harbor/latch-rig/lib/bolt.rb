class Bolt
  def slide(far)
    far
  end

  def lift
    1
  end

  def both
    send(:lift)  # => call ::Bolt.lift
  end
end
