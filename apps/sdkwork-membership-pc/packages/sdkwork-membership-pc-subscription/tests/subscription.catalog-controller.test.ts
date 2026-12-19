import { describe, expect, it, vi } from "vitest";
import { createSdkworkSubscriptionCatalogController } from "../src/subscription-catalog-controller";

const selectedPlan = {
  id: "membership-standard-monthly",
  membershipTierKey: "pro",
  name: "Standard monthly",
  packageNumericId: 202,
  packagePeriodLabel: "Monthly",
  priceLabel: "¥58",
};

describe("sdkwork-membership-pc-subscription catalog controller purchase lifecycle", () => {
  it("submits the selected package through the host checkout port and clears the mutation flag", async () => {
    const purchasePackage = vi.fn().mockResolvedValue({
      amountCny: 58,
      cashierUrl: "https://cashier.test/order-202",
      durationDays: 30,
      orderId: "order-202",
      packageId: 202,
      qrCode: "https://cashier.test/order-202",
      status: "pending",
    });
    const controller = createSdkworkSubscriptionCatalogController({
      service: { purchasePackage },
    });
    controller.selectCheckoutPlan(selectedPlan);

    const result = await controller.purchaseSelectedPlan();

    expect(purchasePackage).toHaveBeenCalledWith({
      packageId: 202,
      paymentMethod: "WECHAT",
    });
    expect(result).toMatchObject({ orderId: "order-202", status: "pending" });
    expect(controller.getState()).toMatchObject({
      isMutating: false,
      selectedCheckoutPlan: selectedPlan,
    });
    expect(controller.getState().lastError).toBeUndefined();
  });

  it("exposes a checkout failure to the dialog and allows a retry", async () => {
    const purchasePackage = vi.fn()
      .mockRejectedValueOnce(new Error("payment provider unavailable"))
      .mockResolvedValueOnce({
        amountCny: 58,
        durationDays: 30,
        orderId: "order-202",
        packageId: 202,
        status: "pending",
      });
    const controller = createSdkworkSubscriptionCatalogController({
      service: { purchasePackage },
    });
    controller.selectCheckoutPlan(selectedPlan);

    await expect(controller.purchaseSelectedPlan()).rejects.toThrow(
      "payment provider unavailable",
    );
    expect(controller.getState()).toMatchObject({
      isMutating: false,
      lastError: "payment provider unavailable",
    });

    await expect(controller.purchaseSelectedPlan()).resolves.toMatchObject({
      orderId: "order-202",
    });
    expect(purchasePackage).toHaveBeenCalledTimes(2);
    expect(controller.getState().lastError).toBeUndefined();
  });

  it("refuses to submit when no checkout plan is selected", async () => {
    const purchasePackage = vi.fn();
    const controller = createSdkworkSubscriptionCatalogController({
      service: { purchasePackage },
    });

    await expect(controller.purchaseSelectedPlan()).rejects.toThrow(
      "No checkout plan selected.",
    );
    expect(purchasePackage).not.toHaveBeenCalled();
  });

  it("clears the selected plan when the checkout modal closes", () => {
    const controller = createSdkworkSubscriptionCatalogController();
    controller.selectCheckoutPlan(selectedPlan);
    expect(controller.getState().selectedCheckoutPlan).toEqual(selectedPlan);

    controller.clearCheckoutPlan();

    expect(controller.getState().selectedCheckoutPlan).toBeNull();
  });
});
