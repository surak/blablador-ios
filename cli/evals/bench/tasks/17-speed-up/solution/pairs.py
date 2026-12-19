from collections import Counter

def count_pairs(nums, target):
    """Number of index pairs i < j with nums[i] + nums[j] == target."""
    seen = Counter()
    n = 0
    for x in nums:
        n += seen[target - x]
        seen[x] += 1
    return n
