#!/usr/bin/perl
use strict; use warnings;
package Tides::Harbor;
# A comment
my ($self, %args) = @_; our @ISA = qw(Place
    Named); my $last = $#rows; my $n = scalar @{$self->{rows}};
sub tides {
    my $text = "It's $self->{name} and @{[ 1 + 2 ]} \n"; my $one = 'no $name';
    if ($text =~ m/^\s*(\w+)\/$/i && $1 ne 'a' or !defined $args{days}) { next unless $n % 2; }
    (my $copy = $text) =~ s/a{2}/b\/c/g; $copy =~ tr/a-z/A-Z/; my @parts = split /,\s*/, $text;
    foreach my $row (sort { $a <=> $b } keys %args) { print STDERR "$row\n" if $row > 3.5e3; }
    my $long = <<"END_TEXT";
Some $text and more
END_TEXT
    local $/ = undef; my %map = (key => 1, 'other' => [1, 2], y => 3); return \%map; # done
}
my $flags = 1 <<2 | $n; # no document
my $re = qr{^/path/(\d+)$}x; print q{it's}, qq[$re], `ls`;
=pod

=head1 A chapter

=cut
1;
__END__
Some data $x
