#pragma once
#define LIMIT 3
#define MIN(a, b) ((a) < (b) ? (a) : (b))

namespace tide {

enum class Water { High, Low = 2 };

template <typename T>
class Harbor : public Place, private Named {
    int depth_ = 3;

public:
    explicit Harbor(std::string name);
    ~Harbor();
    static constexpr int limit = 3;
    std::vector<Tide> &tides(int days = 3) const;
    template <typename K> K find(const std::map<std::string, K> &of);
    std::string name, other;

protected:
    void sort();
};

struct Tide {
    double height{0};
    int hours[24];
};

using Rows = std::vector<Tide>;

}  // namespace tide

template <typename T>
std::vector<tide::Tide> &tide::Harbor<T>::tides(int days) const {
    int local = 3;
}

static inline int main(int argc, char **argv) { return 0; }
