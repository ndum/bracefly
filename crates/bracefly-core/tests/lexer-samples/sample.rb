#!/usr/bin/env ruby
# frozen_string_literal: true

require "json"

=begin
A block comment.
=end
module Shop
  class Item < Base
    include Comparable
    attr_reader :name, :price

    MAX_SIZE = 1_000
    @@count = 0

    def initialize(name:, price: 0.5, **options)
      @name = name
      @options = { "a" => 1, b: :two, "c": nil }
    end

    def self.find(key)
      items.find { |item| item.name == key } || raise(ArgumentError, "no #{key.inspect}\n")
    end

    def empty? = @items.empty?

    def name=(value)
      @name = value.strip.gsub(/\s+\/#{x}/i, ' ') unless value =~ /^a$/
    end

    def <=>(other)
      total = price / 2 / other.price
      $stdout.puts total if ENV["DEBUG"]
    end
  end
end

words = %w[one two] + %i(a b)
sql = <<~SQL.strip
  SELECT * FROM items WHERE id = #{id}
SQL
raw = <<-'EOT'
  no #{code} here
  EOT
puts 'it\'s \n', `ls #{dir}`, ?a
list << item
case value
when 1..10 then puts "small"
when String, :symbol
  yield value if block_given?
else
  begin
    retry
  rescue Foo::Error => e
    warn e.message
  ensure
    done
  end
end
__END__
data def end
