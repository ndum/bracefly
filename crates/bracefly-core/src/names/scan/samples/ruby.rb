module Tides
  LIMIT = 3

  class Harbor < Place
    include Named
    attr_accessor :name, :pier
    COLORS = %w[navy red].freeze

    def initialize(name, days: 3, *rest, &block)
      @name = name
      @rows = []
    end

    def self.of(name) = new(name)

    def empty?
      @rows.empty?
    end

    def name=(own)
    end

    private

    def sort!
    end

    def merge!(other)
    end
  end
end

def draw(rows)
end
